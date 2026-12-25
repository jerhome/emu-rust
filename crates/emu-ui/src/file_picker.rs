//! File selection (design v3.0 §2.2, §4): the system dialog through `rfd` where it works, a built-in egui browser
//! under Docker and as a fallback. This file holds the dialog and the browser's model (listing, navigation,
//! typed path) and its egui drawing (`FileBrowser::show`, keyboard-first).

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use crate::lang::{self, Message};
use crate::platform::running_in_container;

/// Entries shown at most in one folder (a pathological folder must not freeze the interface).
const MAX_ENTRIES: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickerBackend {
    /// System dialog (`rfd`).
    Native,
    /// Built-in egui browser.
    Builtin,
}

/// Container: always the built-in browser (no portal, no desktop). Linux without a session bus and without
/// `zenity` has no working native dialog either. Windows and macOS always have one.
pub(crate) fn picker_backend() -> PickerBackend {
    backend_for(
        running_in_container(),
        cfg!(target_os = "linux"),
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty()),
        || zenity_in_path(std::env::var_os("PATH").as_deref()),
    )
}

fn backend_for(
    in_container: bool,
    linux: bool,
    has_session_bus: bool,
    zenity: impl FnOnce() -> bool,
) -> PickerBackend {
    if in_container || (linux && !has_session_bus && !zenity()) {
        PickerBackend::Builtin
    } else {
        PickerBackend::Native
    }
}

fn zenity_in_path(path: Option<&std::ffi::OsStr>) -> bool {
    path.is_some_and(|p| {
        std::env::split_paths(p).any(|dir| {
            let candidate = dir.join("zenity");
            candidate.is_file()
        })
    })
}

/// Native "open file" dialog (`rfd`) on a worker thread, so the UI thread never blocks; no parent window (the
/// portal and Cocoa parent the dialog to the application anyway). The receiver yields exactly one value: the file, or `None` if cancelled or if the thread
/// could not start.
pub(crate) fn pick_file_in_background(
    title: &str,
    filters: &[(&str, &[&str])],
) -> Receiver<Option<PathBuf>> {
    let (tx, rx) = mpsc::channel();
    let dialog = dialog(title, filters);
    let tx2 = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("file-dialog".into())
        .spawn(move || {
            let _ = tx.send(dialog.pick_file());
        });
    if spawned.is_err() {
        let _ = tx2.send(None);
    }
    rx
}

/// Native "choose folder" dialog on a worker thread, same contract as [`pick_file_in_background`].
pub(crate) fn pick_folder_in_background(title: &str) -> Receiver<Option<PathBuf>> {
    let (tx, rx) = mpsc::channel();
    let dialog = dialog(title, &[]);
    let tx2 = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("folder-dialog".into())
        .spawn(move || {
            let _ = tx.send(dialog.pick_folder());
        });
    if spawned.is_err() {
        let _ = tx2.send(None);
    }
    rx
}

fn dialog(title: &str, filters: &[(&str, &[&str])]) -> rfd::FileDialog {
    let mut d = rfd::FileDialog::new().set_title(title);
    for (name, extensions) in filters {
        d = d.add_filter(*name, extensions);
    }
    d
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BrowserOutcome {
    Picked(PathBuf),
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BrowserEntry {
    pub name: String,
    pub is_dir: bool,
}

/// Model of the built-in browser: current folder, sorted entries, extension filter, typed path.
#[derive(Debug)]
pub(crate) struct FileBrowser {
    dir: PathBuf,
    /// Lower-case extensions without the dot; empty = every file.
    filter: Vec<String>,
    entries: Vec<BrowserEntry>,
    /// Why the folder could not be listed (shown instead of the entries).
    error: Option<Message>,
    /// Content of the path text field.
    pub typed: String,
    /// Give the keyboard focus to the first entry on the next frame (opening, folder change).
    focus_first: bool,
    /// Listing in progress on the worker thread.
    loading: Option<Receiver<Listing>>,
    /// The folder holds more than [`MAX_ENTRIES`] entries: the list is cut.
    truncated: bool,
    /// Nothing visible, but hidden entries exist.
    hidden_only: bool,
}

struct Listing {
    entries: Vec<BrowserEntry>,
    error: Option<Message>,
    truncated: bool,
    hidden_only: bool,
}

fn accepts(filter: &[String], name: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| filter.iter().any(|f| f.eq_ignore_ascii_case(e)))
}

/// Folders first, then files, case-insensitive; hidden entries and files rejected by the filter are skipped.
fn list_dir(dir: &Path, filter: &[String]) -> Listing {
    let mut listing = Listing {
        entries: Vec::new(),
        error: None,
        truncated: false,
        hidden_only: false,
    };
    let read = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => {
            listing.error = Some(Message::new(|_| e.to_string()));
            return listing;
        }
    };
    let mut hidden = 0usize;
    for (seen, entry) in read.flatten().enumerate() {
        if seen >= MAX_ENTRIES * 4 {
            listing.truncated = true;
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            hidden += 1;
            continue;
        }
        // `metadata` follows symlinks: a link to a folder is a folder, a broken link is skipped.
        let Ok(meta) = std::fs::metadata(entry.path()) else {
            continue;
        };
        let is_dir = meta.is_dir();
        if !is_dir && !accepts(filter, &name) {
            continue;
        }
        if listing.entries.len() >= MAX_ENTRIES {
            listing.truncated = true;
            break;
        }
        listing.entries.push(BrowserEntry { name, is_dir });
    }
    listing.hidden_only = listing.entries.is_empty() && hidden > 0;
    listing.entries.sort_by(compare);
    listing
}

impl FileBrowser {
    /// `start` falls back to its first existing ancestor, then to the working directory.
    pub fn new(start: PathBuf, filter: Vec<String>) -> Self {
        let dir = start
            .ancestors()
            .find(|p| p.is_dir())
            .map_or_else(|| PathBuf::from("."), Path::to_owned);
        let mut b = Self {
            dir,
            filter: filter.into_iter().map(|e| e.to_ascii_lowercase()).collect(),
            entries: Vec::new(),
            error: None,
            typed: String::new(),
            focus_first: true,
            loading: None,
            truncated: false,
            hidden_only: false,
        };
        b.refresh();
        b
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn entries(&self) -> &[BrowserEntry] {
        &self.entries
    }

    pub fn error(&self) -> Option<&Message> {
        self.error.as_ref()
    }

    /// Starts listing the current folder on a worker thread (the UI thread never touches the disk); the result is
    /// collected by [`FileBrowser::poll`].
    pub fn refresh(&mut self) {
        self.typed = self.dir.display().to_string();
        self.focus_first = true;
        self.entries.clear();
        self.error = None;
        self.truncated = false;
        self.hidden_only = false;
        // A previous receiver is dropped: its late result is ignored.
        let (tx, rx) = mpsc::channel();
        let dir = self.dir.clone();
        let filter = self.filter.clone();
        let spawned = std::thread::Builder::new()
            .name("file-browser-list".into())
            .spawn(move || {
                let _ = tx.send(list_dir(&dir, &filter));
            });
        match spawned {
            Ok(_) => self.loading = Some(rx),
            Err(e) => {
                self.loading = None;
                self.error = Some(Message::new(|_| e.to_string()));
            }
        }
    }

    /// Collects the listing if it is ready; `true` while it is still loading.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.loading else {
            return false;
        };
        match rx.try_recv() {
            Ok(listing) => {
                self.loading = None;
                self.entries = listing.entries;
                self.error = listing.error;
                self.truncated = listing.truncated;
                self.hidden_only = listing.hidden_only;
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.loading = None;
                self.error = Some(crate::ui::text::BROWSER_LIST_FAILED.into());
                false
            }
        }
    }

    fn accepts(&self, name: &str) -> bool {
        accepts(&self.filter, name)
    }

    /// Goes to the parent folder; `false` at the root.
    pub fn go_up(&mut self) -> bool {
        match self.dir.parent().map(Path::to_owned) {
            Some(p) if !p.as_os_str().is_empty() => {
                self.dir = p;
                self.refresh();
                true
            }
            _ => false,
        }
    }

    /// Activates the entry `index`: a folder is entered, a file is picked.
    pub fn activate(&mut self, index: usize) -> Option<BrowserOutcome> {
        let entry = self.entries.get(index)?.clone();
        let path = self.dir.join(&entry.name);
        if entry.is_dir {
            self.dir = path;
            self.refresh();
            None
        } else {
            Some(BrowserOutcome::Picked(path))
        }
    }

    /// Validates the typed path: a folder is entered, an existing file (accepted by the filter) is picked,
    /// anything else leaves the browser as is and returns `None`.
    pub fn submit_typed(&mut self) -> Option<BrowserOutcome> {
        let text = self.typed.trim();
        if text.is_empty() {
            return None;
        }
        let path = self.dir.join(text); // an absolute path replaces the base
        if path.is_dir() {
            self.dir = path;
            self.refresh();
            None
        } else if path.is_file()
            && path
                .file_name()
                .is_some_and(|n| self.accepts(&n.to_string_lossy()))
        {
            Some(BrowserOutcome::Picked(path))
        } else {
            self.error = Some(crate::ui::text::browser_not_found(text));
            None
        }
    }
}

impl FileBrowser {
    /// Draws the browser inside `ui` (a modal of the caller). Keyboard: Tab / arrows move between entries, Entrée
    /// opens a folder or picks a file, Retour arrière goes up (outside the path field), Échap cancels.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<BrowserOutcome> {
        use crate::ui::text;
        let l = lang::of(ui.ctx());
        let mut outcome = None;
        let loading = self.poll();
        if loading {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        let typing = ui.ctx().text_edit_focused();
        let (escape, back) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                !typing && i.key_pressed(egui::Key::Backspace),
            )
        });
        ui.label(egui::RichText::new(self.dir().display().to_string()).monospace());
        let mut go_up = back;
        let mut submit = false;
        ui.horizontal(|ui| {
            go_up |= ui.button(text::BROWSER_UP.get(l)).clicked();
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.typed)
                    .desired_width(360.0)
                    .hint_text(text::BROWSER_PATH_HINT.get(l)),
            );
            submit |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            submit |= ui.button(text::BROWSER_GO.get(l)).clicked();
        });
        if let Some(e) = self.error() {
            crate::copyable::message(ui, crate::theme::ERROR, e.shown(l));
        }
        if !self.filter.is_empty() {
            ui.label(
                egui::RichText::new(text::browser_filter(l, &self.filter))
                    .small()
                    .weak(),
            );
        }
        let mut activate = None;
        // Focus is given once the list has arrived.
        let focus_first = !loading && std::mem::take(&mut self.focus_first);
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if loading {
                    ui.label(text::BROWSER_LOADING.get(l));
                } else if self.entries().is_empty() && self.error().is_none() {
                    ui.label(if self.hidden_only {
                        text::BROWSER_ONLY_HIDDEN.get(l)
                    } else {
                        text::BROWSER_EMPTY.get(l)
                    });
                }
                for (i, entry) in self.entries().iter().enumerate() {
                    let label = if entry.is_dir {
                        format!("{}/", entry.name)
                    } else {
                        entry.name.clone()
                    };
                    let r = ui.add(egui::Button::new(label).frame(false));
                    if focus_first && i == 0 {
                        r.request_focus();
                    }
                    if r.clicked() {
                        activate = Some(i);
                    }
                }
                if self.truncated {
                    ui.label(
                        egui::RichText::new(text::browser_truncated(l, MAX_ENTRIES))
                            .small()
                            .weak(),
                    );
                }
            });
        ui.add_space(6.0);
        let cancel = ui.button(text::BROWSER_CANCEL.get(l));
        if focus_first && self.entries.is_empty() {
            cancel.request_focus();
        }
        if let Some(i) = activate {
            outcome = self.activate(i);
        } else if submit {
            outcome = self.submit_typed();
        } else if go_up {
            self.go_up();
        }
        if cancel.clicked() || (escape && outcome.is_none()) {
            outcome = Some(BrowserOutcome::Cancelled);
        }
        outcome
    }
}

fn compare(a: &BrowserEntry, b: &BrowserEntry) -> Ordering {
    b.is_dir
        .cmp(&a.is_dir)
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        .then_with(|| a.name.cmp(&b.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_decision() {
        let never = || panic!("zenity must not be looked up");
        assert_eq!(backend_for(true, true, true, never), PickerBackend::Builtin);
        assert_eq!(backend_for(false, true, true, never), PickerBackend::Native);
        assert_eq!(
            backend_for(false, false, false, never),
            PickerBackend::Native
        );
        assert_eq!(
            backend_for(false, true, false, || false),
            PickerBackend::Builtin
        );
        assert_eq!(
            backend_for(false, true, false, || true),
            PickerBackend::Native
        );
    }

    #[test]
    fn zenity_lookup_in_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert!(!zenity_in_path(Some(&path)));
        std::fs::write(dir.path().join("zenity"), "").unwrap();
        assert!(zenity_in_path(Some(&path)));
        assert!(!zenity_in_path(None));
    }

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for d in ["beta", "Alpha", ".hidden"] {
            std::fs::create_dir(dir.path().join(d)).unwrap();
        }
        for f in ["kick.ROM", "game.adf", "notes.txt", ".dot.rom", "Zed.rom"] {
            std::fs::write(dir.path().join(f), "x").unwrap();
        }
        dir
    }

    /// Waits for the worker thread (tests only).
    fn settle(b: &mut FileBrowser) {
        for _ in 0..2000 {
            if !b.poll() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("listing did not finish");
    }

    fn browser(dir: PathBuf, filter: Vec<String>) -> FileBrowser {
        let mut b = FileBrowser::new(dir, filter);
        settle(&mut b);
        b
    }

    fn names(b: &FileBrowser) -> Vec<&str> {
        b.entries().iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn lists_folders_first_filtered_and_sorted() {
        let dir = tree();
        let b = browser(dir.path().to_owned(), vec!["rom".into()]);
        assert_eq!(names(&b), ["Alpha", "beta", "kick.ROM", "Zed.rom"]);
        let all = browser(dir.path().to_owned(), Vec::new());
        assert_eq!(
            names(&all),
            [
                "Alpha",
                "beta",
                "game.adf",
                "kick.ROM",
                "notes.txt",
                "Zed.rom"
            ]
        );
    }

    #[test]
    fn navigation_and_picking() {
        let dir = tree();
        std::fs::write(dir.path().join("Alpha").join("a.rom"), "x").unwrap();
        let mut b = browser(dir.path().to_owned(), vec!["rom".into()]);
        assert_eq!(b.activate(0), None);
        settle(&mut b);
        assert_eq!(b.dir(), dir.path().join("Alpha"));
        assert_eq!(
            b.activate(0),
            Some(BrowserOutcome::Picked(
                dir.path().join("Alpha").join("a.rom")
            ))
        );
        assert!(b.go_up());
        settle(&mut b);
        assert_eq!(b.dir(), dir.path());
        assert_eq!(b.activate(99), None);
    }

    #[test]
    fn typed_path() {
        let dir = tree();
        let mut b = browser(dir.path().to_owned(), vec!["rom".into()]);
        b.typed = "beta".into();
        assert_eq!(b.submit_typed(), None);
        settle(&mut b);
        assert_eq!(b.dir(), dir.path().join("beta"));
        b.typed = dir.path().join("Zed.rom").display().to_string();
        assert_eq!(
            b.submit_typed(),
            Some(BrowserOutcome::Picked(dir.path().join("Zed.rom")))
        );
        b.typed = dir.path().join("notes.txt").display().to_string();
        assert_eq!(b.submit_typed(), None);
        assert!(b.error().is_some());
        b.typed = "  ".into();
        assert_eq!(b.submit_typed(), None);
    }

    #[test]
    fn missing_start_falls_back_to_an_ancestor() {
        let dir = tree();
        let b = browser(dir.path().join("nope/deeper"), Vec::new());
        assert_eq!(b.dir(), dir.path());
    }

    #[test]
    fn root_has_no_parent() {
        let mut b = browser(PathBuf::from("/"), Vec::new());
        assert!(!b.go_up());
    }

    #[test]
    fn hidden_only_folder_is_told_apart_from_empty() {
        let dir = tempfile::tempdir().unwrap();
        let empty = browser(dir.path().to_owned(), Vec::new());
        assert!(!empty.hidden_only && empty.entries().is_empty());
        std::fs::write(dir.path().join(".secret"), "x").unwrap();
        let b = browser(dir.path().to_owned(), Vec::new());
        assert!(b.hidden_only && b.entries().is_empty());
    }

    #[test]
    fn listing_is_cut_at_the_maximum_and_flagged() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..MAX_ENTRIES + 3 {
            std::fs::write(dir.path().join(format!("f{i}.rom")), "").unwrap();
        }
        let b = browser(dir.path().to_owned(), Vec::new());
        assert_eq!(b.entries().len(), MAX_ENTRIES);
        assert!(b.truncated);
        let small = tree();
        assert!(!browser(small.path().to_owned(), Vec::new()).truncated);
    }

    #[test]
    fn refresh_is_asynchronous_until_polled() {
        let dir = tree();
        let mut b = FileBrowser::new(dir.path().to_owned(), Vec::new());
        assert!(b.entries().is_empty());
        settle(&mut b);
        assert!(!b.entries().is_empty());
    }
}
