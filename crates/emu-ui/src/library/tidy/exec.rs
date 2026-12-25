//! Execution side of « Ranger les ROMs… » (FU2b, design v7.1 §3.4.1, `.claude/fb1b-7.1.md`): `apply_tidy` /
//! `undo_tidy` in a worker, then the identity step (`relocate_identities`, then `mark_tidy_identities` only after
//! it succeeded), and the recovery run at start-up and before a direct launch. The sequencing goes through
//! [`TidySteps`] so it is unit-tested without touching the disk.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use emu_library::{
    AbsoluteMoves, Library, LibraryError, PendingSwitch, SwitchChoices, SwitchDirection,
    SwitchMove, SystemInfo, TidyJournalInfo, TidyOptions, TidyPlan, TidyProgress, TidyReport,
    TidySection,
};

use super::text;
use crate::config::DataDirs;
use crate::lang::{Lang, Message, Tr};
use crate::library::worker::{Notify, Task};

/// What the worker ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunKind {
    Tidy,
    Undo,
    /// Start-up / pre-launch replay of an interrupted run.
    Recovery,
    /// Switch to an official system (ADR 0025 §10), with or without moved files.
    Switch,
}

/// Everything the report screen shows. Strings are already sanitized where they come from paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub kind: RunKind,
    /// Report of the run, or of `recover_tidy` after a failed run.
    pub report: Option<TidyReport>,
    /// `RelocateReport::skipped` of every identity step (identity collisions, unreadable registries).
    pub skipped: Vec<(PathBuf, String)>,
    /// Errors and notes, in order.
    pub messages: Vec<Message>,
    /// `last_tidy` after the run: drives « Annuler le dernier rangement ».
    pub last: LastTidy,
    /// Canonical roms root, to show paths relative to it.
    pub root: Option<PathBuf>,
    /// Saves folder, idem (`saves/<core>/…`: no account name in the report).
    pub saves: Option<PathBuf>,
    /// A switch (or its undo) reached its end during this run: the settings and the catalog changed, the screen
    /// reads them again.
    pub switched: Option<PendingSwitch>,
}

impl Outcome {
    pub(crate) fn new(kind: RunKind) -> Self {
        Self {
            kind,
            report: None,
            skipped: Vec::new(),
            messages: Vec::new(),
            last: LastTidy::default(),
            root: None,
            saves: None,
            switched: None,
        }
    }
}

/// The library and runtime calls of the sequence.
pub(crate) trait TidySteps {
    fn recover(&mut self) -> Result<Option<TidyReport>, LibraryError>;
    fn pending(&mut self) -> Result<Vec<(PathBuf, AbsoluteMoves)>, LibraryError>;
    /// `emu_runtime::relocate_identities` on the saves folder; `Ok(skipped)`.
    fn relocate(&mut self, moves: &AbsoluteMoves) -> Result<Vec<(PathBuf, String)>, String>;
    fn mark(&mut self, journal: &Path) -> Result<(), LibraryError>;
    fn last(&mut self) -> Result<Option<TidyJournalInfo>, LibraryError>;
    /// `--save-dir` replaces the usual saves folder: the identity step is left for a later start (rv-fu2b m8),
    /// otherwise it would update the registries of the wrong folder and mark the journal done.
    fn identities_deferred(&self) -> bool;
    /// A switch whose end is due (`Library::pending_switch`).
    fn pending_switch(&mut self) -> Result<Option<PendingSwitch>, LibraryError> {
        Ok(None)
    }
    /// Keys and core of the switch, in the settings file (`Err`: the reason, the end is postponed).
    fn settle_switch(&mut self, _pending: &PendingSwitch) -> Result<(), Message> {
        Ok(())
    }
    fn complete_switch(&mut self, _pending: &PendingSwitch) -> Result<(), LibraryError> {
        Ok(())
    }
    /// Why the undo of this switch journal is refused in advance (`check_switch_undo`), if it is.
    fn switch_undo_refusal(&mut self, _journal: &Path, _custom_id: &str) -> Option<Message> {
        None
    }
}

/// Text of a tidy error (TidyBusy, unreadable journal, other root; anything else as is).
pub(crate) fn error_text(e: &LibraryError) -> Message {
    match e {
        LibraryError::TidyBusy => text::BUSY.into(),
        LibraryError::Journal { path, message } => {
            Message::new(|l| text::journal_unreadable(l, path, message))
        }
        LibraryError::TidyRefused { reason, .. } => {
            let reason = reason.to_string();
            Message::new(|l| text::refused(l, &reason))
        }
        LibraryError::Io { path, source } => Message::new(|l| text::write_error(l, path, source)),
        LibraryError::TidyRootMismatch { journal } => {
            Message::new(|l| text::other_root(l, journal))
        }
        e => {
            let cause = crate::ui::text::sanitize_core_text(&e.to_string());
            Message::new(|_| cause.clone())
        }
    }
}

/// `last_tidy`, read off the UI thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LastTidy {
    pub info: Option<TidyJournalInfo>,
    /// Text of the `last_tidy` error.
    pub error: Option<Message>,
    /// An unreadable journal blocks tidying and undoing until the file is removed.
    pub blocked: bool,
    /// The undo of a switch journal is refused in advance (a unit cannot return, definition recreated…).
    pub undo_refusal: Option<Message>,
}

impl LastTidy {
    pub(crate) fn from_result(r: Result<Option<TidyJournalInfo>, LibraryError>) -> Self {
        match r {
            Ok(info) => Self {
                info,
                ..Self::default()
            },
            Err(e) => {
                let error = error_text(&e);
                Self {
                    info: None,
                    // Another root: tidying here would fail on its in-progress journal, or undo the wrong one.
                    blocked: matches!(
                        e,
                        LibraryError::Journal { .. } | LibraryError::TidyRootMismatch { .. }
                    ),
                    error: Some(error),
                    undo_refusal: None,
                }
            }
        }
    }

    /// « Annuler le dernier rangement » is offered for this journal (newest, closed, not undone, this root).
    pub(crate) fn undo_target(&self) -> Option<&Path> {
        self.info
            .as_ref()
            .filter(|i| i.can_undo() && self.undo_refusal.is_none())
            .map(|i| i.path.as_path())
    }

    /// `last_tidy` plus, for a switch that can be undone, the advance check of its undo.
    pub(crate) fn read<S: TidySteps>(steps: &mut S) -> Self {
        let mut last = Self::from_result(steps.last());
        if let Some((info, switch)) = last
            .info
            .as_ref()
            .filter(|i| i.can_undo())
            .and_then(|i| Some((i, i.switch.as_ref()?)))
        {
            last.undo_refusal = steps.switch_undo_refusal(&info.path, &switch.custom_id);
        }
        last
    }
}

/// « Ranger » is enabled: the preview is settled (no choice pending), something is checked, nothing blocks.
pub(crate) fn can_apply(updating: usize, checked: usize, blocked: bool) -> bool {
    updating == 0 && checked > 0 && !blocked
}

/// Identity step of one closed journal: relocate, then mark only when relocate succeeded (otherwise the journal
/// stays pending and the next start replays it).
fn identities<S: TidySteps>(
    steps: &mut S,
    journal: &Path,
    moves: &AbsoluteMoves,
    out: &mut Outcome,
) {
    if steps.identities_deferred() {
        defer_note(out);
        return;
    }
    match steps.relocate(moves) {
        Ok(skipped) => {
            out.skipped.extend(skipped);
            if let Err(e) = steps.mark(journal) {
                out.messages.push(error_text(&e));
            }
        }
        Err(e) => out
            .messages
            .push(Message::new(|l| text::relocate_failed(l, &e))),
    }
}

fn defer_note(out: &mut Outcome) {
    let note = Message::from(text::IDENTITIES_DEFERRED);
    if !out.messages.contains(&note) {
        out.messages.push(note);
    }
}

/// What `recover_tidy` closed, from `TidyReport::closed` (an interrupted undo is now final).
fn recovered_texts(report: &TidyReport) -> Vec<Tr> {
    let mut v = Vec::new();
    let mut add = |t| {
        if !v.contains(&t) {
            v.push(t);
        }
    };
    for (_, section) in &report.closed {
        add(match section {
            TidySection::Undo => text::UNDO_INTERRUPTED_FINAL,
            TidySection::Tidy => text::RUN_INTERRUPTED_RECOVERED,
        });
    }
    if v.is_empty() {
        v.push(text::INTERRUPTED_RECOVERED);
    }
    v
}

/// End of a switch whose last block is down (ADR 0025 §10.3, §10.5), without any question: keys and core from the
/// journal header, then `complete_switch`. Before the identity step (`F` precedes `I`). A failure leaves the
/// journal « end due »: it blocks tidying and undoing and is retried at each start.
pub(crate) fn complete_pending_switch<S: TidySteps>(steps: &mut S, out: &mut Outcome) {
    let pending = match steps.pending_switch() {
        Ok(Some(pending)) => pending,
        Ok(None) => return,
        Err(e) => {
            out.messages.push(error_text(&e));
            return;
        }
    };
    if let Err(reason) = steps.settle_switch(&pending) {
        out.messages.push(Message::new(|l| {
            text::switch_settings_failed(l, reason.shown(l))
        }));
        return;
    }
    match steps.complete_switch(&pending) {
        Ok(()) => out.switched = Some(pending),
        Err(e) => out.messages.push(Message::new(|l| {
            text::switch_end_failed(l, error_text(&e).shown(l))
        })),
    }
}

/// `recover_tidy`, then the identity step of every pending journal. Errors are reported, never fatal.
pub(crate) fn finish_pending<S: TidySteps>(steps: &mut S, out: &mut Outcome) {
    match steps.recover() {
        Ok(Some(report)) => {
            out.messages
                .extend(recovered_texts(&report).into_iter().map(Message::from));
            if out.report.is_none() {
                out.report = Some(report);
            }
        }
        Ok(None) => {}
        // Another window holds the lock and does this work itself; at start-up, say it is only postponed.
        Err(LibraryError::TidyBusy) => {
            out.messages.push(if out.kind == RunKind::Recovery {
                text::RECOVERY_BUSY.into()
            } else {
                text::BUSY.into()
            });
            return;
        }
        Err(e) => out.messages.push(error_text(&e)),
    }
    complete_pending_switch(steps, out);
    match steps.pending() {
        Ok(list) => {
            for (journal, moves) in list {
                identities(steps, &journal, &moves, out);
            }
        }
        Err(e) => out.messages.push(error_text(&e)),
    }
}

/// After `apply_tidy` / `undo_tidy`: identity step of its journal, or recovery after an `Err` (the partial report
/// is lost: `recover_tidy` closes the journal and gives its own).
pub(crate) fn after_run<S: TidySteps>(
    kind: RunKind,
    result: Result<TidyReport, LibraryError>,
    steps: &mut S,
) -> Outcome {
    let mut out = Outcome::new(kind);
    match result {
        Ok(report) => {
            complete_pending_switch(steps, &mut out);
            if let Some(journal) = &report.journal {
                identities(steps, journal, &report.moved, &mut out);
            }
            out.report = Some(report);
        }
        Err(e) => {
            out.messages.push(error_text(&e));
            let busy = matches!(e, LibraryError::TidyBusy);
            // Another window holds the lock: its own run recovers; nothing to replay here.
            if !busy {
                finish_pending(steps, &mut out);
                if out.report.is_none() {
                    out.messages.push(text::AFTER_ERROR.into());
                }
            }
        }
    }
    out.last = LastTidy::read(steps);
    out
}

/// The real steps: one library connection, the saves folder of the identity registries.
struct RealSteps<'a> {
    library: &'a mut Library,
    options: &'a TidyOptions,
    dirs: &'a DataDirs,
    saves: &'a Path,
    deferred: bool,
}

impl TidySteps for RealSteps<'_> {
    fn recover(&mut self) -> Result<Option<TidyReport>, LibraryError> {
        self.library.recover_tidy(self.options)
    }
    fn pending(&mut self) -> Result<Vec<(PathBuf, AbsoluteMoves)>, LibraryError> {
        self.library.pending_tidy_identities(self.options)
    }
    fn relocate(&mut self, moves: &AbsoluteMoves) -> Result<Vec<(PathBuf, String)>, String> {
        emu_runtime::relocate_identities(self.saves, moves)
            .map(|r| r.skipped)
            .map_err(|e| e.to_string())
    }
    fn mark(&mut self, journal: &Path) -> Result<(), LibraryError> {
        self.library.mark_tidy_identities(self.options, journal)
    }
    fn last(&mut self) -> Result<Option<TidyJournalInfo>, LibraryError> {
        emu_library::last_tidy(self.options)
    }
    fn identities_deferred(&self) -> bool {
        self.deferred
    }
    fn pending_switch(&mut self) -> Result<Option<PendingSwitch>, LibraryError> {
        self.library.pending_switch(self.options)
    }
    fn settle_switch(&mut self, pending: &PendingSwitch) -> Result<(), Message> {
        super::switch::settle_on_disk(self.dirs, pending)
    }
    fn complete_switch(&mut self, pending: &PendingSwitch) -> Result<(), LibraryError> {
        self.library
            .complete_switch(self.options, pending, &self.dirs.custom_systems)
    }
    fn switch_undo_refusal(&mut self, journal: &Path, custom_id: &str) -> Option<Message> {
        undo_refusal(
            self.library
                .check_switch_undo(self.options, journal, &self.dirs.custom_systems),
            custom_id,
            &self.dirs.custom_systems,
            self.options.roms_root(),
        )
    }
}

/// The saves folder is not the usual one of the data folder (`--save-dir`).
pub(crate) fn saves_overridden(dirs: &DataDirs) -> bool {
    dirs.saves != DataDirs::under(&dirs.root).saves
}

/// What the worker runs.
#[derive(Debug, Clone)]
pub(crate) enum Job {
    Apply {
        plan: Box<TidyPlan>,
        selected: Vec<u32>,
    },
    Undo {
        journal: PathBuf,
    },
    Recovery,
    Switch {
        switch: SwitchMove,
        official: Box<SystemInfo>,
        choices: SwitchChoices,
        run: SwitchRun,
    },
}

/// How a switch runs.
#[derive(Debug, Clone)]
pub(crate) enum SwitchRun {
    /// Other id, units to move: `apply_switch`, then the end of the switch.
    WithMoves(Box<TidyPlan>),
    /// No file moves: `rows_move` (other id, no unit) rewrites the rows the official system accepts first.
    Direct { rows_move: bool },
}

impl Job {
    fn kind(&self) -> RunKind {
        match self {
            Job::Apply { .. } => RunKind::Tidy,
            Job::Undo { .. } => RunKind::Undo,
            Job::Recovery => RunKind::Recovery,
            Job::Switch { .. } => RunKind::Switch,
        }
    }
}

fn roms_root(dirs: &DataDirs) -> PathBuf {
    dirs.root.join("roms")
}

/// Runs `job` on this thread (worker side, or before the window exists).
pub(crate) fn run_job(
    dirs: &DataDirs,
    job: Job,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&TidyProgress),
) -> Outcome {
    let kind = job.kind();
    let fail = |msg: Message| {
        let mut out = Outcome::new(kind);
        out.messages.push(msg);
        out
    };
    let options = match TidyOptions::new(&roms_root(dirs), &dirs.tidy_journals) {
        Ok(o) => o.with_systems_dir(&dirs.custom_systems),
        Err(e) => return fail(error_text(&e)),
    };
    let mut library = match Library::open_existing(&dirs.library_db) {
        Ok(l) => l,
        Err(e) => return fail(error_text(&e)),
    };
    let result = match &job {
        Job::Apply { plan, selected } => {
            Some(library.apply_tidy(&options, plan.as_ref(), selected, cancel, progress))
        }
        Job::Undo { journal } => Some(library.undo_tidy(&options, journal, cancel, progress)),
        Job::Recovery => None,
        Job::Switch {
            choices,
            run: SwitchRun::WithMoves(plan),
            ..
        } => Some(library.apply_switch(&options, plan, choices, cancel, progress)),
        Job::Switch { .. } => None,
    };
    // Canonical like the roms root, so that reported paths and messages can be shown as `saves/…`.
    let saves = dirs
        .saves
        .canonicalize()
        .unwrap_or_else(|_| dirs.saves.clone());
    let mut steps = RealSteps {
        library: &mut library,
        options: &options,
        dirs,
        saves: &saves,
        deferred: saves_overridden(dirs),
    };
    let mut out = match result {
        Some(result) => after_run(kind, result, &mut steps),
        None if matches!(job, Job::Switch { .. }) => {
            let Job::Switch {
                switch,
                official,
                choices,
                run,
            } = &job
            else {
                return Outcome::new(kind);
            };
            let rows_move = matches!(run, SwitchRun::Direct { rows_move: true });
            super::switch::run_direct(
                dirs,
                steps.library,
                &options,
                switch,
                official,
                choices,
                rows_move,
            )
        }
        None => {
            let mut out = Outcome::new(kind);
            finish_pending(&mut steps, &mut out);
            out.last = LastTidy::read(&mut steps);
            out
        }
    };
    if let Job::Switch { switch, .. } = &job
        && out.switched.is_none()
        && let Some(r) = &out.report
    {
        if !r.left.is_empty() {
            out.messages.push(Message::new(|l| {
                text::switch_incomplete(l, r.left.len(), &switch.custom_id)
            }));
        } else if r.cancelled {
            out.messages.push(text::SWITCH_INTERRUPTED.into());
        }
    }
    out.root = Some(options.roms_root().to_path_buf());
    // The journals, the database and `systems/` are in the data folder: left out too.
    let hidden = crate::ui::text::HiddenFolders::new(&dirs.root, &[]);
    for m in &mut out.messages {
        *m = m.map(|m| {
            let m = text::relativize_as(&text::relativize(m, options.roms_root()), &saves, "saves");
            crate::ui::text::display_message(&m, &hidden)
        });
    }
    let shown = WithoutFolders::above(&[options.roms_root(), &dirs.tidy_journals]);
    out.last = shown.last(std::mem::take(&mut out.last));
    out.saves = Some(saves);
    out
}

/// `roms/…` or `saves/…` when `p` is under one of them. Elsewhere, never the full path: the file name, with its folder
/// for a journal.
pub(crate) fn shown_path(out: &Outcome, p: &Path) -> PathBuf {
    for (base, name) in [(&out.root, "roms"), (&out.saves, "saves")] {
        if let Some(rel) = base.as_deref().and_then(|b| strip_root(p, b)) {
            return Path::new(name).join(rel);
        }
    }
    if is_journal_file(p) {
        return text::journal_name(p);
    }
    match p.file_name() {
        Some(name) if p.has_root() => name.into(),
        _ => p.to_path_buf(),
    }
}

/// `m` with every absolute form of the roms folder or the saves folder replaced by `roms` / `saves`: plain or
/// Windows verbatim (`\\?\C:\…`, `\\?\UNC\…`), either separator, ASCII case folded on Windows. Safety net for texts
/// that come from other crates and carry a path (the account name must not reach the report or the clipboard).
pub(crate) fn shown_message(out: &Outcome, m: &str) -> String {
    let mut s = m.to_owned();
    for (base, name) in [(&out.root, "roms"), (&out.saves, "saves")] {
        if let Some(b) = base.as_deref() {
            s = replace_root(&s, b, name);
        }
    }
    s
}

fn replace_root(m: &str, base: &Path, name: &str) -> String {
    let mut plain = base.to_string_lossy().replace('\\', "/");
    if let Some(unc) = plain.strip_prefix("//?/UNC/") {
        plain = format!("//{unc}");
    } else if let Some(rest) = plain.strip_prefix("//?/") {
        plain = rest.to_owned();
    }
    let plain = plain.trim_end_matches('/').to_owned();
    if plain.is_empty() {
        return m.to_owned();
    }
    // Same byte length as `m`, so offsets found here are valid in `m`.
    let fold = |s: &str| {
        let s = s.replace('\\', "/");
        if cfg!(windows) {
            s.to_ascii_lowercase()
        } else {
            s
        }
    };
    let hay = fold(m);
    let mut forms = vec![format!("//?/{plain}")];
    if let Some(unc) = plain.strip_prefix("//") {
        forms.push(format!("//?/UNC/{unc}"));
    }
    forms.push(plain);
    let forms: Vec<String> = forms.iter().map(|f| fold(f)).collect();
    let mut out = String::new();
    let mut at = 0;
    while at < m.len() {
        // Earliest match, the longest form first on a tie (verbatim before plain).
        let hit = forms
            .iter()
            .filter_map(|f| {
                let mut from = at;
                while let Some(i) = hay.get(from..)?.find(f.as_str()) {
                    let end = from + i + f.len();
                    if hay[end..].starts_with('/') {
                        return Some((from + i, end));
                    }
                    from = from + i + 1;
                }
                None
            })
            .min_by_key(|&(start, end)| (start, std::cmp::Reverse(end)));
        let Some((start, end)) = hit else { break };
        if !m.is_char_boundary(start) || !m.is_char_boundary(end + 1) {
            break;
        }
        out.push_str(&m[at..start]);
        out.push_str(name);
        out.push('/');
        // The rest of the recognised path is shown with `/` too; it ends at a quote, a line break or `: `.
        // Only the separators are changed: a name that contains `: ` is still whole.
        let tail = &m[end + 1..];
        let stop = tail
            .find(['\n', '"', '\''])
            .into_iter()
            .chain(tail.find(": "))
            .min();
        let next_root = forms
            .iter()
            .filter_map(|f| hay[end + 1..].find(f.as_str()))
            .min();
        let stop = end
            + 1
            + stop
                .into_iter()
                .chain(next_root)
                .min()
                .unwrap_or(tail.len());
        out.push_str(&m[end + 1..stop].replace('\\', "/"));
        at = stop;
    }
    out.push_str(&m[at..]);
    out
}

/// One « skipped » line: the path and the message, both relative.
pub(crate) fn skipped_line(l: Lang, out: &Outcome, p: &Path, m: &str) -> String {
    text::error_line(l, &shown_path(out, p), &shown_message(out, m))
}

/// `p` relative to `base`. Falls back to a textual comparison that ignores the Windows verbatim prefix
/// (`\\?\C:\…`, as `fs::canonicalize` returns it) and the separator kind, because an I/O error text
/// carries the plain form of a path whose root may be verbatim (or the opposite).
pub(crate) fn strip_root(p: &Path, base: &Path) -> Option<PathBuf> {
    if let Ok(rel) = p.strip_prefix(base) {
        return Some(rel.to_path_buf());
    }
    let (p, base) = (plain(p), plain(base));
    let base = base.trim_end_matches('/');
    let rest = if cfg!(windows) && p.len() >= base.len() && p.is_char_boundary(base.len()) {
        // Windows paths are case-insensitive (drive letter `c:` / `C:`).
        p[base.len()..]
            .strip_prefix('/')
            .filter(|_| p[..base.len()].eq_ignore_ascii_case(base))
    } else {
        p.strip_prefix(base)?.strip_prefix('/')
    }?;
    // Non-ASCII case differences are not folded (only noted: file systems fold them differently).
    (!base.is_empty()).then(|| rest.split('/').filter(|c| !c.is_empty()).collect())
}

/// `p` with `/` and without the Windows verbatim prefix.
fn plain(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    // `\\?\UNC\srv\share` is the verbatim form of `\\srv\share`; test it before the plain `\\?\` prefix.
    if let Some(unc) = s.strip_prefix("//?/UNC/") {
        format!("//{unc}")
    } else {
        s.strip_prefix("//?/").map_or(s.clone(), str::to_owned)
    }
}

/// What follows `<p>: ` in `message`. Compared with the known path, at each `: `: a file name may contain one.
fn after_path<'m>(message: &'m str, p: &Path) -> Option<&'m str> {
    let known = plain(p);
    message.match_indices(": ").find_map(|(i, sep)| {
        let head = plain(Path::new(&message[..i]));
        let same = if cfg!(windows) {
            head.eq_ignore_ascii_case(&known)
        } else {
            head == known
        };
        same.then(|| &message[i + sep.len()..])
    })
}

/// One line of `TidyReport::errors`. A `LibraryError::Io` text starts with the absolute path it is about
/// (`<path>: <cause>`): shown relative like the entry, or dropped when it is the entry itself.
pub(crate) fn error_entry(l: Lang, out: &Outcome, p: &Path, message: &str) -> String {
    let shown = shown_path(out, p);
    let message = match after_path(message, p) {
        Some(cause) => cause.to_owned(),
        None => {
            let message = shown_message(out, message);
            match message.split_once(": ") {
                // Neither the entry nor under a known folder: its file name only.
                Some((head, cause)) if Path::new(head).is_absolute() => {
                    let head = text::path(&shown_path(out, Path::new(head)));
                    crate::lang::tr!(l, "{head} : {cause}", "{head}: {cause}")
                }
                _ => message,
            }
        }
    };
    let line = text::error_line(l, &shown, &message);
    if is_journal_file(p) {
        format!("{line} — {}", text::KEEP_JOURNAL_HINT.get(l))
    } else {
        line
    }
}

/// `journal-<unix>[-k].txt`: a journal entry of `TidyReport::errors` (outside the roms folder).
fn is_journal_file(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("journal-") && n.ends_with(".txt"))
}

/// Nothing to recover when no tidying ever ran (no journal folder) or the roms folder is missing.
pub(crate) fn recovery_needed(dirs: &DataDirs) -> bool {
    dirs.tidy_journals.is_dir() && roms_root(dirs).is_dir() && dirs.library_db.is_file()
}

/// Head of the report, worded for a run or an undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReportLines {
    pub headline: String,
    pub cancelled: Option<&'static str>,
    pub left_title: &'static str,
}

pub(crate) fn report_lines(l: Lang, kind: RunKind, r: &TidyReport) -> ReportLines {
    match kind {
        RunKind::Undo => ReportLines {
            // `moved` is the net list of the whole journal, not what came back: not shown as a count.
            headline: if r.left.is_empty()
                && r.errors.is_empty()
                && r.extra_names.is_empty()
                && !r.cancelled
            {
                text::UNDO_ALL_BACK.get(l).to_owned()
            } else {
                text::UNDO_SOME_LEFT.get(l).to_owned()
            },
            cancelled: r.cancelled.then_some(text::UNDO_CANCELLED.get(l)),
            left_title: text::UNDO_LEFT_TITLE.get(l),
        },
        RunKind::Tidy | RunKind::Recovery | RunKind::Switch => ReportLines {
            headline: text::moved(l, r.moved.len(), r.dirs_created, r.dirs_removed),
            cancelled: r.cancelled.then_some(text::CANCELLED.get(l)),
            left_title: text::LEFT_TITLE.get(l),
        },
    }
}

/// One line per extra name left behind (`TidyReport::extra_names`), paths relative to the roms folder.
pub(crate) fn extra_name_lines(l: Lang, out: &Outcome, r: &TidyReport) -> Vec<String> {
    r.extra_names
        .iter()
        .map(|n| extra_name_line(l, out, n))
        .collect()
}

fn extra_name_line(l: Lang, out: &Outcome, n: &emu_library::TidyExtraName) -> String {
    text::extra_name(l, &shown_path(out, &n.remove), &shown_path(out, &n.keep))
}

/// A run that may have written `config.toml` (a switch, its undo, the end of a switch replayed): the settings are read
/// again, even when the run did not reach the end of the switch.
pub(crate) fn settings_may_have_changed(out: &Outcome) -> bool {
    out.switched.is_some() || matches!(out.kind, RunKind::Switch | RunKind::Recovery)
}

/// « Bascule faite » / « Bascule annulée » when the run reached the end of a switch.
pub(crate) fn switched_line(l: Lang, out: &Outcome) -> Option<String> {
    let p = out.switched.as_ref()?;
    Some(match p.direction {
        SwitchDirection::Undo => text::switch_undone(l, &text::system_name(&p.switch.custom_id)),
        _ => text::switch_done(l, &text::system_name(&p.switch.official_id)),
    })
}

/// The whole report as plain text, what « Copier le rapport » puts in the clipboard.
pub(crate) fn report_text(l: Lang, out: &Outcome) -> String {
    let mut lines: Vec<String> = out
        .messages
        .iter()
        .map(|m| shown_message(out, m.shown(l)))
        .collect();
    lines.extend(switched_line(l, out));
    if let Some(r) = &out.report {
        let report = report_lines(l, out.kind, r);
        lines.push(report.headline.clone());
        lines.extend(report.cancelled.map(str::to_owned));
        if !r.left.is_empty() {
            lines.push(report.left_title.to_owned());
            lines.extend(
                r.left
                    .iter()
                    .map(|(p, b)| text::left(l, &shown_path(out, p), b)),
            );
        }
        if !r.extra_names.is_empty() {
            lines.push(text::EXTRA_NAMES_TITLE.get(l).to_owned());
            lines.extend(extra_name_lines(l, out, r));
        }
        if !r.errors.is_empty() {
            lines.push(text::ERRORS_TITLE.get(l).to_owned());
            lines.extend(r.errors.iter().map(|(p, m)| error_entry(l, out, p, m)));
        }
    }
    if !out.skipped.is_empty() {
        lines.push(text::SKIPPED_TITLE.get(l).to_owned());
        lines.extend(out.skipped.iter().map(|(p, m)| skipped_line(l, out, p, m)));
    }
    crate::copyable::joined(&lines)
}

/// Problems of a run, an undo or the start-up recovery, written to the « Journal » (in English): failures as errors,
/// games left in place, save collisions and messages as warnings. Nothing is written for a clean run.
pub(crate) fn log_outcome(out: &Outcome) {
    let errors: Vec<Message> = out
        .report
        .iter()
        .flat_map(|r| r.errors.iter())
        .map(|(p, m)| Message::new(|l| error_entry(l, out, p, m)))
        .collect();
    for line in recovery_log(out) {
        if errors.contains(&line) {
            tracing::error!("{}", text::journal_line(out.kind, line.log()));
        } else if line != Message::from(text::SKIPPED_TITLE) {
            tracing::warn!("{}", text::journal_line(out.kind, line.log()));
        }
    }
}

/// Lines logged after the start-up recovery: messages, what was left or failed, identity collisions.
fn recovery_log(out: &Outcome) -> Vec<Message> {
    let mut lines: Vec<Message> = out
        .messages
        .iter()
        .map(|m| m.map(|m| shown_message(out, m)))
        .collect();
    if let Some(r) = &out.report {
        for (p, b) in &r.left {
            lines.push(Message::new(|l| text::left(l, &shown_path(out, p), b)));
        }
        for (p, m) in &r.errors {
            lines.push(Message::new(|l| error_entry(l, out, p, m)));
        }
        for name in &r.extra_names {
            lines.push(Message::new(|l| extra_name_line(l, out, name)));
        }
    }
    if !out.skipped.is_empty() {
        lines.push(text::SKIPPED_TITLE.into());
        for (p, m) in &out.skipped {
            lines.push(Message::new(|l| skipped_line(l, out, p, m)));
        }
    }
    lines
}

/// Sample report of `--screen library-tidy-report` (paths under the data folder; nothing exists or moves).
pub(crate) fn demo_outcome(dirs: &DataDirs) -> Outcome {
    let root = roms_root(dirs);
    let mut out = Outcome::new(RunKind::Tidy);
    out.report = Some(TidyReport {
        journal: Some(dirs.tidy_journals.join("journal-1763840000.txt")),
        moved: vec![
            (root.join("Sonic.md"), root.join("megadrive/Sonic.md")),
            (root.join("Zelda.sfc"), root.join("snes/Zelda.sfc")),
            (root.join("Crash.cue"), root.join("psx/Crash/Crash.cue")),
            (root.join("Crash.bin"), root.join("psx/Crash/Crash.bin")),
        ],
        left: vec![
            (
                root.join("Tetris.gb"),
                emu_library::TidyBlock::Conflict {
                    existing: PathBuf::from("gb/Tetris.gb"),
                },
            ),
            (root.join("Doom"), emu_library::TidyBlock::ChangedSincePlan),
        ],
        errors: vec![(
            root.join("Myst.iso"),
            // The `LibraryError::Io` text of a sharing violation on Windows, as the library reports it.
            format!(
                "{}: The process cannot access the file because it is being used by another process. (os error 32)",
                root.join("Myst.iso").display()
            ),
        )],
        dirs_created: 3,
        dirs_removed: 0,
        cancelled: false,
        ..TidyReport::default()
    });
    out.skipped.push((
        dirs.saves.join("snes9x/.emu-rust-games"),
        "snes/Zelda.sfc is already the path of another game: save left under the old path"
            .to_owned(),
    ));
    out.last = LastTidy::from_result(Ok(Some(TidyJournalInfo {
        path: dirs.tidy_journals.join("journal-1763840000.txt"),
        created_unix: 1_763_840_000,
        moved: 4,
        undone: false,
        complete: true,
        identities_done: true,
        end_due: false,
        switch: None,
    })));
    out.root = Some(root);
    out.saves = Some(dirs.saves.clone());
    out
}

/// Leaves the data folder out of what a worker says: the text of an unreadable folder starts with its full path.
pub(crate) struct WithoutFolders(crate::ui::text::HiddenFolders);

impl WithoutFolders {
    /// The folders `inside` keep their own name, what is above them goes away.
    pub(crate) fn above(inside: &[&Path]) -> Self {
        // The library reports the canonical form of the ROM folder, which may be a link.
        let parents: Vec<PathBuf> = inside
            .iter()
            .flat_map(|p| {
                let parent = p.parent();
                let real = p.canonicalize().ok();
                [
                    parent.map(Path::to_path_buf),
                    parent.and_then(|p| p.canonicalize().ok()),
                    real.and_then(|p| p.parent().map(Path::to_path_buf)),
                ]
            })
            .flatten()
            .collect();
        let data = parents.first().cloned().unwrap_or_default();
        Self(crate::ui::text::HiddenFolders::new(&data, &parents))
    }

    pub(crate) fn message(&self, m: &Message) -> Message {
        m.map(|m| crate::ui::text::display_message(m, &self.0))
    }

    pub(crate) fn last(&self, mut last: LastTidy) -> LastTidy {
        for m in [&mut last.error, &mut last.undo_refusal]
            .into_iter()
            .flatten()
        {
            *m = self.message(m);
        }
        last
    }
}

pub(crate) type RunTask = Task<TidyProgress, Outcome>;

pub(crate) fn spawn_run(dirs: DataDirs, job: Job, notify: Notify) -> RunTask {
    Task::spawn_pinning_catalog("tidy-run", notify, move |cancel, progress| {
        run_job(&dirs, job, cancel, &mut |p: &TidyProgress| {
            progress(p.clone())
        })
    })
}

/// For the analysis worker: `last_tidy` read off the UI thread, and for a switch that can be undone, the advance
/// check of its undo (`library`: the worker's own connection).
pub(crate) fn read_last(
    options: &TidyOptions,
    library: Option<&Library>,
    systems_dir: &Path,
) -> LastTidy {
    let mut last = LastTidy::from_result(emu_library::last_tidy(options));
    if let Some(m) = &mut last.error {
        *m = m.map(|m| text::relativize(m, options.roms_root()));
    }
    if let (Some(library), Some(info)) = (library, &last.info)
        && info.can_undo()
        && let Some(switch) = &info.switch
    {
        last.undo_refusal = undo_refusal(
            library.check_switch_undo(options, &info.path, systems_dir),
            &switch.custom_id,
            systems_dir,
            options.roms_root(),
        );
    }
    last
}

/// Reason of a refused undo of a switch journal (`None`: the undo is possible).
/// The cause of a refusal (`SwitchNotReversible` groups three) is read from the names in `systems/`, like
/// `switch::end_block`.
fn undo_refusal(
    checked: Result<(), LibraryError>,
    custom_id: &str,
    systems_dir: &Path,
    roms_root: &Path,
) -> Option<Message> {
    match checked {
        Ok(()) => None,
        Err(LibraryError::TidyRefused { .. }) => Some(undo_refusal_text(custom_id, systems_dir)),
        Err(e) => Some(error_text(&e).map(|m| text::relativize(m, roms_root))),
    }
}

fn undo_refusal_text(custom_id: &str, systems_dir: &Path) -> Message {
    if systems_dir.join(format!("{custom_id}.toml")).exists() {
        return Message::new(|l| text::switch_undo_recreated(l, custom_id));
    }
    let retired = emu_library::retired_customs(systems_dir)
        .iter()
        .any(|r| r.id == custom_id && r.why == emu_library::Retirement::Replaced);
    if retired {
        text::SWITCH_UNDO_REFUSED_UNIT.into()
    } else {
        text::SWITCH_UNDO_REFUSED_MISSING.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emu_library::TidyBlock;

    fn shown(out: &Outcome) -> Vec<&str> {
        out.messages.iter().map(|m| m.shown(Lang::Fr)).collect()
    }

    #[test]
    fn settings_are_read_again_after_a_switch_or_a_recovery_even_incomplete() {
        for (kind, expected) in [
            (RunKind::Switch, true),
            (RunKind::Recovery, true),
            (RunKind::Tidy, false),
            (RunKind::Undo, false),
        ] {
            assert_eq!(settings_may_have_changed(&Outcome::new(kind)), expected);
        }
    }

    fn refused() -> Result<(), LibraryError> {
        Err(LibraryError::TidyRefused {
            journal: PathBuf::from("j"),
            reason: emu_library::TidyRefusal::SwitchNotReversible,
        })
    }

    #[test]
    fn the_refusal_of_an_undo_names_its_cause_from_the_systems_folder() {
        let dir = tempfile::tempdir().unwrap();
        let systems = dir.path();
        let roms = Path::new("/r/roms");
        let say = || {
            let why = undo_refusal(refused(), "mine", systems, roms).unwrap();
            why.shown(Lang::Fr).to_owned()
        };
        // Nothing retired, nothing recreated: the retired file is missing.
        assert!(say().contains("remettez-le"), "{}", say());
        // The retired file is there (replaced): same text, the units are the cause.
        std::fs::write(systems.join("mine.toml"), "format = 1\n").unwrap();
        emu_library::retire_custom(systems, "mine", emu_library::Retirement::Replaced, 5).unwrap();
        assert!(say().contains("un jeu ne peut pas revenir"), "{}", say());
        // Recreated definition: delete it first.
        std::fs::write(systems.join("mine.toml"), "format = 1\n").unwrap();
        assert!(
            say().contains("supprimez d'abord le système (mine)"),
            "{}",
            say()
        );
        std::fs::remove_file(systems.join("mine.toml")).unwrap();
        // The retired file is gone: put it back.
        for r in emu_library::retired_customs(systems) {
            std::fs::remove_file(systems.join(".retired").join(r.file.file_name().unwrap()))
                .unwrap();
        }
        assert!(say().contains("remettez-le"), "{}", say());
        assert_eq!(undo_refusal(Ok(()), "mine", systems, roms), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_real_place_of_a_linked_rom_folder_is_not_shown() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("disk").join("games");
        std::fs::create_dir_all(&real).unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let roms = data.join("roms");
        std::os::unix::fs::symlink(&real, &roms).unwrap();
        // The temporary folder is always hidden: look at what is left of the path inside it.
        let real = roms.canonicalize().unwrap();
        let said = Message::new(|_| format!("{}: denied", real.join("snes").display()));
        let shown = WithoutFolders::above(&[&roms]).message(&said);
        assert_eq!(shown.log(), "games/snes: denied");
    }

    /// What the task of the preview, and the end of a run, say of a journal folder that cannot be read.
    #[test]
    fn a_journal_folder_that_cannot_be_read_is_named_without_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = DataDirs::under(dir.path());
        std::fs::create_dir_all(roms_root(&dirs)).unwrap();
        // A file where the folder is expected.
        std::fs::write(&dirs.tidy_journals, b"").unwrap();
        Library::open(&dirs.library_db).unwrap();
        let folder = dirs.tidy_journals.file_name().unwrap().to_str().unwrap();
        let check = |m: &Message| {
            for l in [Lang::Fr, Lang::En] {
                let m = m.shown(l);
                assert!(m.contains(folder), "{m}");
                assert!(!m.contains(dir.path().to_str().unwrap()), "{m}");
            }
        };
        let out = run_job(&dirs, Job::Recovery, &AtomicBool::new(false), &mut |_| {});
        check(out.last.error.as_ref().expect("unreadable"));
        out.messages.iter().for_each(check);

        let shown = WithoutFolders::above(&[&roms_root(&dirs), &dirs.tidy_journals]);
        let options = TidyOptions::new(&roms_root(&dirs), &dirs.tidy_journals).unwrap();
        let last = shown.last(read_last(&options, None, &dirs.custom_systems));
        check(last.error.as_ref().expect("unreadable"));
        let unreadable = Err(LibraryError::Io {
            path: dirs.tidy_journals.clone(),
            source: std::io::Error::other("denied"),
        });
        let refusal = undo_refusal(unreadable, "mine", &dirs.custom_systems, &roms_root(&dirs));
        let last = shown.last(LastTidy {
            undo_refusal: refusal,
            ..LastTidy::default()
        });
        check(last.undo_refusal.as_ref().expect("refused"));
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<String>,
        recover: Option<Result<Option<TidyReport>, LibraryError>>,
        pending: Vec<(PathBuf, AbsoluteMoves)>,
        relocate_fails: bool,
        last: Option<TidyJournalInfo>,
        deferred: bool,
    }

    impl TidySteps for Fake {
        fn recover(&mut self) -> Result<Option<TidyReport>, LibraryError> {
            self.calls.push("recover".into());
            self.recover.take().unwrap_or(Ok(None))
        }
        fn pending(&mut self) -> Result<Vec<(PathBuf, AbsoluteMoves)>, LibraryError> {
            self.calls.push("pending".into());
            Ok(std::mem::take(&mut self.pending))
        }
        fn relocate(&mut self, moves: &AbsoluteMoves) -> Result<Vec<(PathBuf, String)>, String> {
            self.calls.push(format!("relocate {}", moves.len()));
            if self.relocate_fails {
                Err("registre verrouillé".into())
            } else {
                Ok(vec![(PathBuf::from("/s/a"), "collision".into())])
            }
        }
        fn mark(&mut self, journal: &Path) -> Result<(), LibraryError> {
            self.calls.push(format!("mark {}", journal.display()));
            Ok(())
        }
        fn last(&mut self) -> Result<Option<TidyJournalInfo>, LibraryError> {
            self.calls.push("last".into());
            Ok(self.last.clone())
        }
        fn identities_deferred(&self) -> bool {
            self.deferred
        }
    }

    fn info(undone: bool, complete: bool) -> TidyJournalInfo {
        TidyJournalInfo {
            path: PathBuf::from("/j/journal-1.txt"),
            created_unix: 1,
            moved: 2,
            undone,
            complete,
            identities_done: false,
            end_due: false,
            switch: None,
        }
    }

    fn report(journal: Option<&str>) -> TidyReport {
        TidyReport {
            journal: journal.map(PathBuf::from),
            moved: vec![(PathBuf::from("/r/a.sfc"), PathBuf::from("/r/snes/a.sfc"))],
            ..TidyReport::default()
        }
    }

    fn closed(section: TidySection) -> TidyReport {
        TidyReport {
            closed: vec![(PathBuf::from("/j/journal-1.txt"), section)],
            ..report(Some("/j/journal-1.txt"))
        }
    }

    #[test]
    fn apply_relocates_then_marks_its_journal() {
        let mut f = Fake::default();
        let out = after_run(RunKind::Tidy, Ok(report(Some("/j/journal-1.txt"))), &mut f);
        assert_eq!(f.calls, ["relocate 1", "mark /j/journal-1.txt", "last"]);
        assert_eq!(out.skipped.len(), 1);
        assert!(out.messages.is_empty());
    }

    #[test]
    fn no_journal_means_no_identity_step() {
        let mut f = Fake::default();
        after_run(RunKind::Tidy, Ok(report(None)), &mut f);
        assert_eq!(f.calls, ["last"]);
    }

    #[test]
    fn failed_relocate_does_not_mark() {
        let mut f = Fake {
            relocate_fails: true,
            ..Fake::default()
        };
        let out = after_run(RunKind::Undo, Ok(report(Some("/j/journal-1.txt"))), &mut f);
        assert_eq!(f.calls, ["relocate 1", "last"]);
        assert_eq!(out.messages.len(), 1);
    }

    #[test]
    fn error_recovers_then_finishes_pending() {
        let mut f = Fake {
            recover: Some(Ok(Some(closed(TidySection::Tidy)))),
            pending: vec![(PathBuf::from("/j/journal-1.txt"), Vec::new())],
            last: Some(info(false, true)),
            ..Fake::default()
        };
        let err = LibraryError::Journal {
            path: PathBuf::from("/j/journal-1.txt"),
            message: "écriture impossible".into(),
        };
        let out = after_run(RunKind::Tidy, Err(err), &mut f);
        assert_eq!(
            f.calls,
            [
                "recover",
                "pending",
                "relocate 0",
                "mark /j/journal-1.txt",
                "last"
            ]
        );
        assert!(out.report.is_some());
        assert!(shown(&out)[1].contains(text::RUN_INTERRUPTED_RECOVERED.get(Lang::Fr)));
    }

    #[test]
    fn busy_neither_recovers_nor_relocates() {
        let mut f = Fake::default();
        let out = after_run(RunKind::Tidy, Err(LibraryError::TidyBusy), &mut f);
        assert_eq!(f.calls, ["last"]);
        assert_eq!(shown(&out), [text::BUSY.get(Lang::Fr)]);
    }

    #[test]
    fn interrupted_undo_is_reported_as_final() {
        let mut f = Fake {
            recover: Some(Ok(Some(closed(TidySection::Undo)))),
            ..Fake::default()
        };
        let mut out = Outcome::new(RunKind::Recovery);
        finish_pending(&mut f, &mut out);
        assert_eq!(shown(&out), [text::UNDO_INTERRUPTED_FINAL.get(Lang::Fr)]);
    }

    #[test]
    fn recovery_wording_follows_the_closed_sections() {
        // No `closed` entry (older report): wording that fits both cases.
        let mut f = Fake {
            recover: Some(Ok(Some(report(Some("/j/journal-1.txt"))))),
            ..Fake::default()
        };
        let mut out = Outcome::new(RunKind::Recovery);
        finish_pending(&mut f, &mut out);
        assert_eq!(shown(&out), [text::INTERRUPTED_RECOVERED.get(Lang::Fr)]);
        // A run and an undo closed together: both are said, once each.
        let mut both = closed(TidySection::Tidy);
        both.closed
            .push((PathBuf::from("/j/journal-2.txt"), TidySection::Undo));
        both.closed
            .push((PathBuf::from("/j/journal-3.txt"), TidySection::Undo));
        let mut f = Fake {
            recover: Some(Ok(Some(both))),
            ..Fake::default()
        };
        let mut out = Outcome::new(RunKind::Recovery);
        finish_pending(&mut f, &mut out);
        assert_eq!(
            shown(&out),
            [
                text::RUN_INTERRUPTED_RECOVERED.get(Lang::Fr),
                text::UNDO_INTERRUPTED_FINAL.get(Lang::Fr)
            ]
        );
    }

    #[test]
    fn recovery_after_a_failure_keeps_the_errors_of_its_report() {
        let mut r = closed(TidySection::Tidy);
        r.errors.push((
            PathBuf::from("/r/journal-2.txt"),
            "journal illisible".into(),
        ));
        let mut f = Fake {
            recover: Some(Ok(Some(r))),
            ..Fake::default()
        };
        let err = LibraryError::Io {
            path: PathBuf::from("/j/journal-1.txt"),
            source: std::io::Error::other("disque plein"),
        };
        let out = after_run(RunKind::Tidy, Err(err), &mut f);
        assert_eq!(out.report.as_ref().unwrap().errors.len(), 1);
        assert!(shown(&out)[0].contains("Erreur de fichier"));
        assert!(shown(&out)[0].contains("disque plein"));
        assert!(!shown(&out).contains(&text::AFTER_ERROR.get(Lang::Fr)));
    }

    #[test]
    fn extra_names_are_shown_relative_and_stop_the_all_back_headline() {
        let mut out = Outcome::new(RunKind::Undo);
        out.root = Some(PathBuf::from("/data/roms"));
        let mut r = report(Some("/j/journal-1.txt"));
        assert_eq!(
            report_lines(Lang::Fr, RunKind::Undo, &r).headline,
            text::UNDO_ALL_BACK.get(Lang::Fr)
        );
        r.extra_names.push(emu_library::TidyExtraName {
            remove: PathBuf::from("/data/roms/snes/a.sfc"),
            keep: PathBuf::from("/data/roms/a.sfc"),
        });
        assert_eq!(
            report_lines(Lang::Fr, RunKind::Undo, &r).headline,
            text::UNDO_SOME_LEFT.get(Lang::Fr)
        );
        let lines = extra_name_lines(Lang::Fr, &out, &r);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("roms/snes/a.sfc"));
        assert!(lines[0].contains("roms/a.sfc est gardé"));
        assert!(!lines[0].contains("/data"));
        assert!(!lines[0].contains("supprimez"));
        out.report = Some(r);
        assert!(
            recovery_log(&out)
                .iter()
                .any(|l| l.log().contains("is kept"))
        );
    }

    #[test]
    fn write_error_texts_are_neutral_and_relative() {
        let t = text::write_error(
            Lang::Fr,
            Path::new(r"\\?\C:\d\roms\a.iso"),
            &std::io::Error::from_raw_os_error(32),
        );
        assert!(
            t.starts_with("Erreur de fichier") && !t.contains("//?/"),
            "{t}"
        );
        assert!(t.contains("ouvert par un autre programme"), "{t}");
        let stale = text::write_error(
            Lang::Fr,
            Path::new("/r"),
            &std::io::Error::new(std::io::ErrorKind::InvalidInput, "x"),
        );
        assert!(stale.contains("autre dossier de ROMs") && !stale.contains("Écriture"));
        assert_eq!(
            text::relativize("C:/d/roms/a.iso : x", Path::new(r"\\?\C:\d\roms")),
            "C:/d/roms/a.iso : x".replace("C:/d/roms/", "roms/")
        );
        let j = error_entry(
            Lang::Fr,
            &Outcome::new(RunKind::Recovery),
            Path::new("/j/journal-9.txt"),
            "illisible",
        );
        assert!(
            j.contains("déplacez ce journal") && j.contains("gardez-le"),
            "{j}"
        );
        let t = text::block(Lang::Fr, &TidyBlock::NotWritable { dir: "a".into() });
        assert!(t.contains("ouvert dans un autre programme"), "{t}");
    }

    #[test]
    fn block_texts_for_read_only_and_not_writable() {
        for b in [
            TidyBlock::ReadOnlyFile {
                path: PathBuf::from("Sonic.md"),
            },
            TidyBlock::NotWritable {
                dir: PathBuf::from("."),
            },
            TidyBlock::NotWritable {
                dir: PathBuf::from("snes"),
            },
        ] {
            let t = text::block(Lang::Fr, &b);
            assert!(t.contains("jamais"), "{t}");
            assert!(t.contains("relancez"), "{t}");
            assert!(!t.contains("supprimez"), "{t}");
        }
        let t = text::block(
            Lang::Fr,
            &TidyBlock::NotWritable {
                dir: PathBuf::from("."),
            },
        );
        assert!(
            t.contains("le dossier roms") && !t.contains("roms/."),
            "{t}"
        );
        let t = text::block(
            Lang::Fr,
            &TidyBlock::ReadOnlyFile {
                path: PathBuf::from("a/Sonic.md"),
            },
        );
        assert!(t.contains("roms/a/Sonic.md"), "{t}");
    }

    #[test]
    fn busy_at_start_up_postpones_the_recovery() {
        let mut f = Fake {
            recover: Some(Err(LibraryError::TidyBusy)),
            pending: vec![(PathBuf::from("/j/journal-1.txt"), Vec::new())],
            ..Fake::default()
        };
        let mut out = Outcome::new(RunKind::Recovery);
        finish_pending(&mut f, &mut out);
        assert_eq!(f.calls, ["recover"]);
        assert_eq!(shown(&out), [text::RECOVERY_BUSY.get(Lang::Fr)]);
    }

    #[test]
    fn save_dir_override_defers_the_identity_step() {
        let mut f = Fake {
            pending: vec![
                (PathBuf::from("/j/journal-1.txt"), Vec::new()),
                (PathBuf::from("/j/journal-2.txt"), Vec::new()),
            ],
            deferred: true,
            ..Fake::default()
        };
        let mut out = Outcome::new(RunKind::Recovery);
        finish_pending(&mut f, &mut out);
        assert_eq!(f.calls, ["recover", "pending"]);
        assert_eq!(shown(&out), [text::IDENTITIES_DEFERRED.get(Lang::Fr)]);
        let mut f = Fake {
            deferred: true,
            ..Fake::default()
        };
        let out = after_run(RunKind::Tidy, Ok(report(Some("/j/journal-1.txt"))), &mut f);
        assert_eq!(f.calls, ["last"]);
        assert_eq!(shown(&out), [text::IDENTITIES_DEFERRED.get(Lang::Fr)]);
    }

    /// An absolute path of the platform (a drive letter on Windows) from a `/` path.
    fn abs(p: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:{}", p.replace('/', "\\")))
        } else {
            PathBuf::from(p)
        }
    }

    #[test]
    fn strip_root_ignores_the_verbatim_prefix_and_separator_kind() {
        let rel = |p: &str, b: &str| strip_root(Path::new(p), Path::new(b));
        assert_eq!(
            rel("//?/C:/r/roms/a.bin", "C:/r/roms"),
            Some(PathBuf::from("a.bin"))
        );
        assert_eq!(
            rel("C:/r/roms/a.bin", "//?/C:/r/roms"),
            Some(PathBuf::from("a.bin"))
        );
        assert_eq!(
            rel(r"C:\r\roms\sub\a.bin", r"\\?\C:\r\roms"),
            Some(["sub", "a.bin"].iter().collect())
        );
        assert_eq!(
            rel(r"\\?\UNC\srv\share\roms\a.bin", r"\\srv\share\roms"),
            Some(PathBuf::from("a.bin"))
        );
        assert_eq!(
            rel(r"\\srv\share\roms\sub\a.bin", r"\\?\UNC\srv\share\roms"),
            Some(["sub", "a.bin"].iter().collect())
        );
        assert_eq!(rel("C:/r/romsX/a.bin", "C:/r/roms"), None);
        assert_eq!(rel("C:/other/a.bin", "//?/C:/r/roms"), None);
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_root_with_plain_io_text_does_not_leak_the_absolute_path() {
        let mut out = Outcome::new(RunKind::Tidy);
        out.root = Some(PathBuf::from(r"\\?\C:\data\roms"));
        let entry = Path::new(r"\\?\C:\data\roms\Myst.iso");
        let line = error_entry(
            Lang::Fr,
            &out,
            entry,
            r"C:\data\roms\Myst.bin: access denied (os error 5)",
        );
        assert_eq!(
            line,
            "roms/Myst.iso : roms/Myst.bin: access denied (os error 5)"
        );
    }

    #[test]
    fn saves_override_is_detected_against_the_data_folder() {
        let mut dirs = DataDirs::under(&abs("/data"));
        assert!(!saves_overridden(&dirs));
        dirs.saves = abs("/elsewhere/saves");
        assert!(saves_overridden(&dirs));
    }

    #[test]
    fn error_entries_drop_the_absolute_path_of_the_io_text() {
        let mut out = Outcome::new(RunKind::Tidy);
        let root = abs("/home/u/data/roms");
        out.root = Some(root.clone());
        let entry = root.join("Myst.iso");
        let entry = entry.as_path();
        let io = |name: &str, cause: &str| format!("{}: {cause}", root.join(name).display());
        let line = error_entry(
            Lang::Fr,
            &out,
            entry,
            &io("Myst.iso", "fichier utilisé (os error 32)"),
        );
        assert!(line.starts_with("roms/Myst.iso : fichier utilisé (os error 32)"));
        assert!(line.contains(text::SHARING_HINT.get(Lang::Fr)));
        assert!(!line.contains("home/u"));
        let line = error_entry(
            Lang::Fr,
            &out,
            entry,
            &io("Myst.bin", "accès refusé (os error 13)"),
        );
        assert_eq!(
            line,
            "roms/Myst.iso : roms/Myst.bin: accès refusé (os error 13)"
        );
        let line = error_entry(
            Lang::Fr,
            &out,
            entry,
            "aucun système choisi : laissé en place",
        );
        assert_eq!(
            line,
            "roms/Myst.iso : aucun système choisi : laissé en place"
        );
    }

    #[test]
    fn no_full_path_is_shown_when_a_file_name_contains_a_colon() {
        let mut out = Outcome::new(RunKind::Tidy);
        let root = abs("/home/u/data/roms");
        out.root = Some(root.clone());
        out.saves = Some(abs("/home/u/data/saves"));
        let entry = root.join("Zelda: Link.sfc");
        let (other, outside) = (root.join("Zelda: Oracle.sfc"), abs("/home/u/other/x.toml"));
        let mut r = report(None);
        for about in [&entry, &other, &outside] {
            let text = format!("{}: access denied (os error 13)", about.display());
            r.errors.push((entry.clone(), text));
        }
        out.report = Some(r);
        let shown = report_text(Lang::En, &out);
        let lines: Vec<&str> = shown.lines().collect();
        assert_eq!(
            lines[lines.len() - 3..],
            [
                "roms/Zelda: Link.sfc: access denied (os error 13)",
                "roms/Zelda: Link.sfc: roms/Zelda: Oracle.sfc: access denied (os error 13)",
                "roms/Zelda: Link.sfc: x.toml: access denied (os error 13)",
            ]
        );
    }

    #[test]
    fn the_report_is_copied_in_the_language_of_the_interface() {
        let mut out = demo_outcome(&DataDirs::under(&abs("/data")));
        out.messages.push(text::IDENTITIES_DEFERRED.into());
        let (fr, en) = (report_text(Lang::Fr, &out), report_text(Lang::En, &out));
        assert!(
            fr.contains("Laissés en place :\n") && fr.contains("Erreurs :\n"),
            "{fr}"
        );
        assert_eq!(
            en,
            "Saves not updated for the organized games: another saves folder is used (--save-dir). It will be done at \
             the next start without --save-dir.\n\
             Files moved: 4 · folders created: 3 · folders removed: 0\n\
             Left in place:\n\
             roms/Tetris.gb: another file is already at roms/gb/Tetris.gb\n\
             roms/Doom: changed since the preview\n\
             Errors:\n\
             roms/Myst.iso: The process cannot access the file because it is being used by another process. (os error \
             32) — file open in another program: close it, then start organizing again (the game stayed in its place)\n\
             Saves not updated:\n\
             saves/snes9x/.emu-rust-games: snes/Zelda.sfc is already the path of another game: save left under the old \
             path"
        );
    }

    #[test]
    fn demo_report_shows_a_text_the_library_produces() {
        let dirs = DataDirs::under(&abs("/data"));
        let out = demo_outcome(&dirs);
        let r = out.report.as_ref().unwrap();
        let (p, m) = &r.errors[0];
        let line = error_entry(Lang::Fr, &out, p, m);
        assert!(line.contains(text::SHARING_HINT.get(Lang::Fr)));
        assert!(!line.contains("data/"));
        assert!(!line.contains("data\\"));
    }

    #[test]
    fn recovery_errors_do_not_stop_the_pending_step() {
        let mut f = Fake {
            recover: Some(Err(LibraryError::TidyRootMismatch {
                journal: PathBuf::from("/j/journal-9.txt"),
            })),
            pending: vec![(PathBuf::from("/j/journal-1.txt"), Vec::new())],
            ..Fake::default()
        };
        let mut out = Outcome::new(RunKind::Recovery);
        finish_pending(&mut f, &mut out);
        assert_eq!(
            f.calls,
            ["recover", "pending", "relocate 0", "mark /j/journal-1.txt"]
        );
        assert!(shown(&out)[0].contains("autre dossier des ROMs"));
    }

    #[test]
    fn undo_is_offered_only_for_a_closed_journal_not_undone() {
        let last = |i| LastTidy::from_result(Ok(i));
        assert!(last(Some(info(false, true))).undo_target().is_some());
        assert!(last(Some(info(true, true))).undo_target().is_none());
        assert!(last(Some(info(false, false))).undo_target().is_none());
        assert!(last(None).undo_target().is_none());
        let unreadable = LastTidy::from_result(Err(LibraryError::Journal {
            path: PathBuf::from("/j/journal-2.txt"),
            message: "x".into(),
        }));
        assert!(unreadable.undo_target().is_none());
        assert!(unreadable.blocked);
        let other = LastTidy::from_result(Err(LibraryError::TidyRootMismatch {
            journal: PathBuf::from("/j/journal-2.txt"),
        }));
        assert!(other.undo_target().is_none());
        assert!(other.blocked);
        assert!({
            let error = unreadable.error.as_ref().unwrap();
            error.shown(Lang::Fr).contains("déplacez-le")
        });
    }

    #[test]
    fn apply_needs_a_settled_preview() {
        assert!(can_apply(0, 3, false));
        assert!(!can_apply(1, 3, false));
        assert!(!can_apply(0, 0, false));
        assert!(!can_apply(0, 3, true));
    }

    #[test]
    fn recovery_log_lists_messages_left_and_collisions() {
        let mut out = Outcome::new(RunKind::Recovery);
        out.messages.push(text::UNDO_INTERRUPTED_FINAL.into());
        let mut r = report(Some("/j/journal-1.txt"));
        r.left.push((
            PathBuf::from("/r/b.sfc"),
            emu_library::TidyBlock::ChangedSincePlan,
        ));
        out.report = Some(r);
        out.skipped
            .push((PathBuf::from("/s/x"), "chemin déjà pris".into()));
        let log = recovery_log(&out);
        let log: Vec<&str> = log.iter().map(Message::log).collect();
        assert_eq!(log[0], text::UNDO_INTERRUPTED_FINAL.get(Lang::En));
        assert!(log[1].contains("changed since the preview"));
        assert_eq!(log[2], text::SKIPPED_TITLE.get(Lang::En));
        assert!(log[3].contains("chemin déjà pris"));
    }

    #[test]
    fn error_without_recovery_report_says_games_stay_tidied() {
        let mut f = Fake::default();
        let err = LibraryError::Journal {
            path: PathBuf::from("/j/journal-1.txt"),
            message: "écriture impossible".into(),
        };
        let out = after_run(RunKind::Tidy, Err(err), &mut f);
        assert_eq!(
            *shown(&out).last().unwrap(),
            text::AFTER_ERROR.get(Lang::Fr)
        );
    }

    #[test]
    fn saves_folder_is_relativized_in_messages() {
        let m = text::relativize_as(
            "Sauvegardes non mises à jour : /home/u/data/saves/snes9x/x illisible",
            Path::new("/home/u/data/saves"),
            "saves",
        );
        assert_eq!(m, "Sauvegardes non mises à jour : saves/snes9x/x illisible");
    }

    #[test]
    fn a_failure_is_reported_in_the_chosen_language_and_logged_in_english() {
        let mut out = Outcome::new(RunKind::Tidy);
        out.root = Some(PathBuf::from("/d/roms"));
        out.messages.push(Message::new(|l| {
            crate::lang::tr!(l, "Illisible : {p}", "Unreadable: {p}", p = "/d/roms/a.sfc")
        }));
        assert_eq!(report_text(Lang::Fr, &out), "Illisible : roms/a.sfc");
        assert_eq!(report_text(Lang::En, &out), "Unreadable: roms/a.sfc");
        assert_eq!(recovery_log(&out)[0].log(), "Unreadable: roms/a.sfc");
    }

    #[test]
    fn report_text_has_every_section() {
        let mut out = Outcome::new(RunKind::Tidy);
        out.root = Some(PathBuf::from("/d/roms"));
        out.saves = Some(PathBuf::from("/d/saves"));
        out.messages.push("note".into());
        out.skipped
            .push((PathBuf::from("/d/saves/a/.reg"), "illisible".into()));
        let t = report_text(Lang::Fr, &out);
        assert!(
            t.contains("note") && t.contains(text::SKIPPED_TITLE.get(Lang::Fr)),
            "{t}"
        );
        assert!(t.contains("saves/a/.reg") && !t.contains("/d/saves"), "{t}");
    }

    #[test]
    fn skipped_message_with_a_verbatim_path_is_relative() {
        let mut out = Outcome::new(RunKind::Tidy);
        out.root = Some(abs("/Users/u/data/roms"));
        out.saves = Some(abs("/Users/u/data/saves"));
        let m = if cfg!(windows) {
            r"Sauvegarde \\?\C:\Users\u\data\roms\c64\Maniac Mansion.zip déjà prise"
        } else {
            "Sauvegarde /Users/u/data/roms/c64/Maniac Mansion.zip déjà prise"
        };
        out.skipped
            .push((abs("/Users/u/data/saves/c64/.reg"), m.into()));
        let t = report_text(Lang::Fr, &out);
        assert!(t.contains("roms/c64/Maniac Mansion.zip"), "{t}");
        assert!(!t.contains("?") && !t.contains("Users"), "{t}");
        let line = skipped_line(Lang::Fr, &out, &out.skipped[0].0, m);
        assert!(!line.contains("Users"), "{line}");
    }

    #[test]
    fn shown_message_handles_plain_unc_and_case_forms() {
        let mut out = Outcome::new(RunKind::Tidy);
        out.root = Some(PathBuf::from("/d/roms"));
        assert_eq!(
            shown_message(&out, "a /d/roms/x et /d/roms/y"),
            "a roms/x et roms/y"
        );
        assert_eq!(shown_message(&out, "/d/romsX/x"), "/d/romsX/x");
        out.root = Some(PathBuf::from(r"\\?\UNC\srv\share\roms"));
        assert_eq!(
            shown_message(&out, r"\\srv\share\roms\a et \\?\UNC\srv\share\roms\b"),
            "roms/a et roms/b"
        );
        if cfg!(windows) {
            out.root = Some(PathBuf::from(r"C:\D\Roms"));
            assert_eq!(shown_message(&out, r"\\?\c:\d\roms\x"), "roms/x");
        }
    }

    #[test]
    fn report_paths_are_relative_to_roms_and_saves() {
        let mut out = Outcome::new(RunKind::Tidy);
        out.root = Some(PathBuf::from("/home/u/data/roms"));
        out.saves = Some(PathBuf::from("/home/u/data/saves"));
        assert_eq!(
            shown_path(&out, Path::new("/home/u/data/roms/snes/a.sfc")),
            Path::new("roms/snes/a.sfc")
        );
        assert_eq!(
            shown_path(&out, Path::new("/home/u/data/saves/snes9x/.emu-rust-games")),
            Path::new("saves/snes9x/.emu-rust-games")
        );
        assert_eq!(shown_path(&out, Path::new("/elsewhere/x")), Path::new("x"));
    }

    #[test]
    fn undo_report_has_its_own_wording() {
        let mut r = report(Some("/j/journal-1.txt"));
        let undo = report_lines(Lang::Fr, RunKind::Undo, &r);
        assert_eq!(undo.headline, text::UNDO_ALL_BACK.get(Lang::Fr));
        assert_eq!(undo.left_title, text::UNDO_LEFT_TITLE.get(Lang::Fr));
        r.cancelled = true;
        let undo = report_lines(Lang::Fr, RunKind::Undo, &r);
        assert_eq!(undo.cancelled, Some(text::UNDO_CANCELLED.get(Lang::Fr)));
        assert_eq!(undo.headline, text::UNDO_SOME_LEFT.get(Lang::Fr));
        r.cancelled = false;
        r.errors
            .push((PathBuf::from("/r/b.sfc"), "accès refusé".into()));
        assert_eq!(
            report_lines(Lang::Fr, RunKind::Undo, &r).headline,
            text::UNDO_SOME_LEFT.get(Lang::Fr)
        );
        r.cancelled = true;
        let tidy = report_lines(Lang::Fr, RunKind::Tidy, &r);
        assert_eq!(tidy.cancelled, Some(text::CANCELLED.get(Lang::Fr)));
        assert!(tidy.headline.contains("Fichiers déplacés : 1"));
    }

    #[test]
    fn undo_confirmation_recalls_date_and_files() {
        let t = text::undo_confirm(Lang::Fr, 4, 1_763_840_000);
        // Local time: the day may shift with the zone, not the month (2025-11-22 19:33 UTC).
        assert!(t.contains("11/2025 à "));
        let en = text::undo_confirm(Lang::En, 4, 1_763_840_000);
        assert!(en.contains(" of 2025-11-2"), "{en}");
        let (_, time) = en.split_once(" at ").unwrap();
        let time = time.split(' ').next().unwrap();
        assert!(time.len() == 5 && time.contains(':'), "24 hours: {en}");
        assert!(t.contains("4 fichier(s)"));
        assert_eq!(text::apply(Lang::Fr, 3), "Ranger 3 jeu(x)");
        let checked = |n| text::summary(Lang::En, n, n, 12, n);
        assert_eq!(
            [checked(1), checked(2)],
            [
                "Checked: 1 game, 1 file, 12 bytes · 1 destination folder",
                "Checked: 2 games, 2 files, 12 bytes · 2 destination folders"
            ]
        );
        let left = |n| text::switch_incomplete(Lang::En, n, "x");
        assert!(left(1).contains("1 game is still") && left(1).contains("sort it out"));
        assert!(left(2).contains("2 games are still") && left(2).contains("sort them out"));
        assert_eq!(text::CLOSE_WITHOUT_TIDY.get(Lang::Fr), "Fermer sans ranger");
        assert!(text::UNDO.get(Lang::Fr).ends_with('…'));
    }

    #[test]
    fn error_texts_name_the_file_without_its_folder() {
        let error_text = |e: &LibraryError| error_text(e).shown(Lang::Fr).to_owned();
        assert_eq!(
            error_text(&LibraryError::TidyBusy),
            text::BUSY.get(Lang::Fr)
        );
        assert!(
            text::BUSY
                .get(Lang::Fr)
                .contains("une autre fenêtre d'emu-rust range déjà")
        );
        let t = error_text(&LibraryError::Journal {
            path: PathBuf::from("/data/rangement/journal-5.txt"),
            message: "ligne 3 invalide".into(),
        });
        assert!(t.contains("rangement/journal-5.txt") && !t.contains("/data"));
        assert!(t.contains("ligne 3 invalide"));
        assert!(t.contains("illisible") && t.contains("déplacez-le"));
        assert!(!t.contains("supprimez"));
        let t = error_text(&LibraryError::TidyRefused {
            journal: PathBuf::from("/j/journal-5.txt"),
            reason: emu_library::TidyRefusal::AlreadyUndone,
        });
        assert!(t.contains("this reorganization has already been undone"));
        assert!(!t.contains("illisible"));
        let t = error_text(&LibraryError::Io {
            path: PathBuf::from("/j/journal-5.txt"),
            source: std::io::Error::other("écriture du journal interrompue"),
        });
        assert!(t.starts_with("Erreur de fichier"));
        assert!(!t.contains("illisible"));
        let t = error_text(&LibraryError::TidyRootMismatch {
            journal: PathBuf::from("/data/rangement/journal-6.txt"),
        });
        assert!(t.contains("autre dossier des ROMs"));
        // Removing it would lose the record of where the files went.
        assert!(!t.contains("supprimez"));
        assert!(t.contains("Lancez d'abord emu-rust sur l'autre dossier"));
    }
}
