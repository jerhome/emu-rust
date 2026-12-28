//! Built-in manual: `docs/manuel.md` and `docs/manuel.en.md` embedded at build time, parsed once, shown as a page.

mod markdown;

use std::sync::OnceLock;

use egui::text::{LayoutJob, TextFormat};
use egui::{FontFamily, FontId, Key, Modifiers, RichText, ScrollArea, Ui};

use crate::lang::{self, Lang, Tr};
use crate::theme;
use markdown::{Block, Span};

pub(crate) mod text {
    use crate::lang::Tr;

    pub const BUTTON: Tr = Tr::new("Aide", "Help");
    pub const CLOSE: Tr = Tr::new("Fermer", "Close");
    pub const CONTENTS: Tr = Tr::new("Sommaire", "Contents");
    pub const ARCADE_FREE_PLAY: Tr = Tr::new(
        "Avec FinalBurn Neo, la partie gratuite est activée d'office quand le jeu la propose. MAME 2003-Plus a son \
         propre menu pour la partie gratuite.",
        "With FinalBurn Neo, free play is turned on by itself when the game offers it. MAME 2003-Plus has its own \
         menu for free play.",
    );
    pub const MACHINE_KEYS: Tr = Tr::new(
        "Touches spéciales des ordinateurs ajoutés",
        "Special keys of the added computers",
    );
    pub const KEYS_HINT: Tr = Tr::new(
        "Flèches Haut/Bas : défiler · Gauche/Droite : changer de section · Tab : sommaire · Échap : fermer",
        "Up/Down arrows: scroll · Left/Right: change section · Tab: contents · Esc: close",
    );
}

/// Marker of the « Clavier » section, opened from the key configuration.
pub(crate) const KEYBOARD: &str = "keyboard";

const MANUALS: Tr = Tr::new(
    include_str!("../../../../docs/manuel.md"),
    include_str!("../../../../docs/manuel.en.md"),
);
const SCROLL_STEP: f32 = 60.0;
const PAGE_STEP: f32 = 420.0;

pub(crate) struct Section {
    pub title: String,
    /// Name given by the `<!-- section: … -->` marker before the title, the same in every language.
    pub anchor: String,
    /// Those of the `###` titles inside the section.
    pub sub_anchors: Vec<String>,
    pub blocks: Vec<Block>,
}

pub(crate) struct Doc {
    pub sections: Vec<Section>,
}

impl Doc {
    /// Splits at `##` titles; what precedes the first one (the `#` title and intro) becomes "Introduction".
    pub(crate) fn parse(src: &str) -> Self {
        let mut sections = vec![Section {
            title: "Introduction".into(),
            anchor: "introduction".into(),
            sub_anchors: Vec::new(),
            blocks: Vec::new(),
        }];
        let mut marker = String::new();
        for block in markdown::parse(src) {
            match &block {
                Block::Marker(name) => {
                    marker.clone_from(name);
                    continue;
                }
                Block::Heading { level: 2, spans } => {
                    sections.push(Section {
                        anchor: std::mem::take(&mut marker),
                        title: markdown::plain(spans),
                        sub_anchors: Vec::new(),
                        blocks: Vec::new(),
                    });
                    continue;
                }
                Block::Heading { level: 3, .. } => {
                    if let Some(last) = sections.last_mut() {
                        last.sub_anchors.push(std::mem::take(&mut marker));
                    }
                }
                _ => {}
            }
            if let Some(last) = sections.last_mut() {
                last.blocks.push(block);
            }
        }
        if sections[0].blocks.is_empty() {
            sections.remove(0);
        }
        Self { sections }
    }

    /// Section by anchor (`"keyboard"`), by `###` anchor, or by its number prefix ("4").
    pub(crate) fn find(&self, key: &str) -> Option<usize> {
        let key = key.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        self.sections
            .iter()
            .position(|s| s.anchor == key)
            .or_else(|| {
                self.sections
                    .iter()
                    .position(|s| s.sub_anchors.contains(&key))
            })
            .or_else(|| {
                let n: usize = key.parse().ok()?;
                self.sections
                    .iter()
                    .position(|s| s.title.starts_with(&format!("{n}.")))
            })
    }
}

/// The embedded manual, parsed on first use. The sections are the same, in the same order, in every language.
pub(crate) fn manual(l: Lang) -> &'static Doc {
    static DOCS: [OnceLock<Doc>; Lang::ALL.len()] = [const { OnceLock::new() }; Lang::ALL.len()];
    DOCS[l as usize].get_or_init(|| Doc::parse(MANUALS.get(l)))
}

#[derive(Debug, Default)]
pub(crate) struct HelpState {
    pub section: usize,
    scroll: f32,
}

impl HelpState {
    /// Jumps to the section named by `anchor` (unknown or `None`: first section).
    pub(crate) fn open(&mut self, anchor: Option<&str>) {
        self.section = anchor
            .and_then(|a| Lang::ALL.iter().find_map(|l| manual(*l).find(a)))
            .unwrap_or(0);
        self.scroll = 0.0;
    }

    fn select(&mut self, index: usize) {
        if index != self.section {
            self.section = index;
            self.scroll = 0.0;
        }
    }
}

/// True for the key presses that open the manual (F1, `?` typed, Ctrl+H). Never Cmd+H (macOS hides the app).
/// Call only when no text field has the focus and no dialog is open.
pub(crate) fn open_requested(ui: &Ui) -> bool {
    ui.input_mut(|i| {
        let question = i
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Text(t) if t == "?"));
        question
            || i.consume_key(Modifiers::NONE, Key::F1)
            || i.consume_key(Modifiers::CTRL, Key::H)
    })
}

/// One frame of the manual page. Returns `true` when the user closes it.
pub(crate) fn show(ui: &mut Ui, doc: &Doc, state: &mut HelpState) -> bool {
    let l = lang::of(ui.ctx());
    let mut close = false;
    let last = doc.sections.len().saturating_sub(1);
    state.section = state.section.min(last);

    let (esc, left, right, up, down, pgup, pgdn) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::ArrowLeft),
            i.consume_key(Modifiers::NONE, Key::ArrowRight),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::PageUp),
            i.consume_key(Modifiers::NONE, Key::PageDown),
        )
    });
    close |= esc;
    if left && state.section > 0 {
        state.select(state.section - 1);
    }
    if right && state.section < last {
        state.select(state.section + 1);
    }
    if up {
        state.scroll = (state.scroll - SCROLL_STEP).max(0.0);
    }
    if down {
        state.scroll += SCROLL_STEP;
    }
    if pgup {
        state.scroll = (state.scroll - PAGE_STEP).max(0.0);
    }
    if pgdn {
        state.scroll += PAGE_STEP;
    }

    egui::Panel::left("help-toc")
        .exact_size(220.0)
        .frame(
            egui::Frame::NONE
                .fill(theme::PANEL)
                .inner_margin(theme::SP_M),
        )
        .show(ui, |ui| {
            ui.label(
                RichText::new(text::CONTENTS.get(l))
                    .size(theme::FONT_SECTION)
                    .color(theme::TEXT),
            );
            ui.add_space(theme::SP_S);
            for (i, s) in doc.sections.iter().enumerate() {
                let r = ui.selectable_label(i == state.section, &s.title);
                if r.clicked() {
                    state.select(i);
                }
            }
            ui.add_space(theme::SP_L);
            if ui.button(text::CLOSE.get(l)).clicked() {
                close = true;
            }
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(theme::BG).inner_margin(theme::SP_L))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text::KEYS_HINT.get(l))
                    .size(theme::FONT_SMALL)
                    .color(theme::TEXT_WEAK),
            );
            ui.add_space(theme::SP_S);
            // Over an arcade game: what the manual cannot say, the keys of this player.
            if let Some(keys) = crate::arcade_free_play::published(ui.ctx()) {
                for line in [
                    crate::ui::text::arcade_coin(l, &keys.coin, &keys.start),
                    text::ARCADE_FREE_PLAY.get(l).to_owned(),
                ] {
                    ui.label(RichText::new(line).color(theme::TEXT));
                }
                ui.add_space(theme::SP_S);
            }
            let out = ScrollArea::vertical()
                .id_salt("help-scroll")
                .auto_shrink([false, false])
                .vertical_scroll_offset(state.scroll)
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(760.0));
                    if let Some(section) = doc.sections.get(state.section) {
                        render_blocks(ui, &section.blocks);
                        if section.anchor == KEYBOARD {
                            machine_keys(ui, l);
                        }
                    }
                });
            state.scroll = out.state.clamped_offset().y;
        });
    close
}

/// What the keys of the added computers are on the keyboard of the player.
fn machine_keys(ui: &mut Ui, l: Lang) {
    let title = RichText::new(text::MACHINE_KEYS.get(l));
    ui.add_space(theme::SP_M);
    ui.label(title.size(theme::FONT_SECTION).color(theme::ACCENT));
    ui.add_space(theme::SP_XS);
    for (machine, keys) in crate::computer::special_keys::special_keys(l) {
        let keys: Vec<String> = keys
            .iter()
            .map(|(key, own)| format!("{key} = {own}"))
            .collect();
        let line = crate::cores_ui::text::labeled(l, &machine, &keys.join(", "));
        ui.label(RichText::new(line).color(theme::TEXT));
        ui.add_space(theme::SP_XS);
    }
    for note in crate::computer::special_keys::DISK_NOTES {
        ui.label(RichText::new(note.get(l)).color(theme::TEXT));
        ui.add_space(theme::SP_XS);
    }
}

fn body_format(color: egui::Color32, bold: bool, code: bool) -> TextFormat {
    let (family, size) = if code {
        (FontFamily::Monospace, theme::FONT_BODY - 1.0)
    } else {
        (FontFamily::Proportional, theme::FONT_BODY)
    };
    TextFormat {
        font_id: FontId::new(size, family),
        color: if bold { egui::Color32::WHITE } else { color },
        background: if code {
            theme::CARD
        } else {
            egui::Color32::TRANSPARENT
        },
        ..Default::default()
    }
}

fn job(
    ui: &Ui,
    prefix: &str,
    spans: &[Span],
    size_color: Option<(f32, egui::Color32)>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    let base = |bold, code| match size_color {
        Some((size, color)) => {
            let mut f = body_format(color, bold, code);
            if !code {
                f.font_id.size = size;
            }
            f
        }
        None => body_format(theme::TEXT, bold, code),
    };
    if !prefix.is_empty() {
        job.append(prefix, 0.0, base(false, false));
    }
    for s in spans {
        match s {
            Span::Text(t) => job.append(t, 0.0, base(false, false)),
            Span::Bold(t) => job.append(t, 0.0, base(true, false)),
            Span::Code(t) => job.append(t, 0.0, base(false, true)),
        }
    }
    job
}

fn render_blocks(ui: &mut Ui, blocks: &[Block]) {
    for block in blocks {
        match block {
            Block::Marker(_) => {}
            Block::Heading { level, spans } => {
                ui.add_space(theme::SP_M);
                let (size, color) = match level {
                    1 | 2 => (theme::FONT_TITLE, theme::TEXT),
                    _ => (theme::FONT_SECTION, theme::ACCENT),
                };
                ui.label(job(ui, "", spans, Some((size, color))));
                ui.add_space(theme::SP_XS);
            }
            Block::Paragraph(spans) => {
                ui.label(job(ui, "", spans, None));
                ui.add_space(theme::SP_S);
            }
            Block::List { ordered, items } => {
                for (n, item) in items.iter().enumerate() {
                    let marker = if *ordered {
                        format!("{}.  ", n + 1)
                    } else {
                        "•  ".to_string()
                    };
                    ui.label(job(ui, &marker, item, None));
                }
                ui.add_space(theme::SP_S);
            }
            Block::Code(code) => {
                egui::Frame::NONE
                    .fill(theme::CARD)
                    .corner_radius(theme::RADIUS)
                    .inner_margin(theme::SP_S)
                    .show(ui, |ui| {
                        ui.label(RichText::new(code).monospace().color(theme::TEXT));
                    });
                ui.add_space(theme::SP_S);
            }
            Block::Table { header, rows } => {
                let id = ui.next_auto_id();
                egui::Grid::new(id)
                    .striped(true)
                    .spacing([theme::SP_L, theme::SP_XS])
                    .show(ui, |ui| {
                        for cell in header {
                            ui.label(job(ui, "", cell, Some((theme::FONT_BODY, theme::ACCENT))));
                        }
                        ui.end_row();
                        for row in rows {
                            for cell in row {
                                ui.label(job(ui, "", cell, None));
                            }
                            ui.end_row();
                        }
                    });
                ui.add_space(theme::SP_S);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(block: &Block) -> Vec<&Span> {
        match block {
            Block::Heading { spans, .. } | Block::Paragraph(spans) => spans.iter().collect(),
            Block::List { items, .. } => items.iter().flatten().collect(),
            Block::Table { header, rows } => header
                .iter()
                .chain(rows.iter().flatten())
                .flatten()
                .collect(),
            Block::Code(_) | Block::Marker(_) => Vec::new(),
        }
    }

    #[test]
    fn each_manual_parses_entirely() {
        for l in Lang::ALL {
            let doc = manual(l);
            assert!(doc.sections.len() >= 7, "{l:?}: {}", doc.sections.len());
            assert!(doc.sections.iter().all(|s| !s.blocks.is_empty()));
            let blocks: Vec<&Block> = doc.sections.iter().flat_map(|s| &s.blocks).collect();
            assert!(blocks.iter().any(|b| matches!(b, Block::Table { .. })));
            // No raw Markdown markers left over from a parser gap (a bold run cut by the end of a line).
            for block in blocks {
                assert!(!matches!(block, Block::Marker(_)), "{l:?}: {block:?}");
                for span in spans(block) {
                    if let Span::Text(t) = span {
                        assert!(
                            !t.contains("**") && !t.contains("<!--") && !t.starts_with('|'),
                            "{l:?}: {t}"
                        );
                    }
                }
            }
        }
    }

    /// « Aide » opens the same section whatever the language.
    #[test]
    fn both_manuals_have_the_same_markers() {
        let markers = |l| -> Vec<(&str, &[String])> {
            manual(l)
                .sections
                .iter()
                .map(|s| (s.anchor.as_str(), s.sub_anchors.as_slice()))
                .collect()
        };
        let french = markers(Lang::Fr);
        assert_eq!(french, markers(Lang::En));
        let all: Vec<&str> = french
            .iter()
            .flat_map(|(a, subs)| std::iter::once(*a).chain(subs.iter().map(String::as_str)))
            .collect();
        assert!(
            all.iter().all(|a| !a.is_empty()),
            "a title without marker: {all:?}"
        );
        let unique: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len(), "{all:?}");
    }

    #[test]
    fn anchors_resolve() {
        for (l, title) in [(Lang::Fr, "4. Clavier"), (Lang::En, "4. Keyboard")] {
            let doc = manual(l);
            assert_eq!(doc.sections[doc.find(KEYBOARD).unwrap()].title, title);
            assert_eq!(doc.sections[doc.find("4").unwrap()].title, title);
            assert_eq!(doc.find("host-key"), doc.find("in-game"));
            assert!(doc.find("inconnu").is_none());
            assert!(doc.find("").is_none());
        }
    }

    #[test]
    fn open_unknown_goes_to_first() {
        let mut s = HelpState::default();
        s.open(Some(KEYBOARD));
        assert!(s.section > 0);
        s.open(Some("nope"));
        assert_eq!(s.section, 0);
        s.open(None);
        assert_eq!(s.section, 0);
    }

    #[test]
    fn the_keyboard_section_names_the_keys_of_the_added_computers() {
        for (l, expected) in [
            (
                Lang::Fr,
                vec![
                    "ZX Spectrum : Caps Shift = Maj gauche, Symbol Shift = Ctrl gauche",
                    "Option = F2, Select = F3, Start = F4",
                    "Pomme ouverte = Alt, Pomme fermée = Alt Gr",
                    "STOP = Tab, CNT = Ctrl gauche, RAZ = Alt",
                    "Macintosh : ⌘ = Alt",
                    "OPT.1 = Alt, OPT.2 = Alt Gr, HELP = F11, BREAK = Pause, UNDO = Fin, ROLL UP = Page suiv.",
                    "KIGOU = Impr. écran, TOUROKU = Arrêt défil",
                    "change celle du second lecteur",
                    "que les dix premières",
                    "demande quelle disquette",
                ],
            ),
            (
                Lang::En,
                vec![
                    "ZX Spectrum: Caps Shift = Left Shift, Symbol Shift = Left Ctrl",
                    "Break = Pause, Atari = key below Esc",
                    "Open Apple = Alt, Closed Apple = Alt Gr",
                    "STOP = Tab, CNT = Left Ctrl, RAZ = Alt",
                    "Macintosh: ⌘ = Alt",
                    "OPT.1 = Alt, OPT.2 = Alt Gr, HELP = F11, BREAK = Pause, UNDO = End, ROLL UP = Page Down",
                    "KIGOU = Print Screen, TOUROKU = Scroll Lock",
                    "changes the one in the second drive",
                    "only the first ten",
                    "asks which disk to start",
                ],
            ),
        ] {
            let ctx = egui::Context::default();
            lang::set(&ctx, l);
            let doc = manual(l);
            let shown = |section: usize| {
                let mut state = HelpState {
                    section,
                    ..HelpState::default()
                };
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 20_000.0),
                    )),
                    ..egui::RawInput::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    show(ui, doc, &mut state);
                });
                out.textures_delta.clear();
                let text = |s: &egui::epaint::ClippedShape| match &s.shape {
                    egui::Shape::Text(t) => t.galley.text().to_owned(),
                    _ => String::new(),
                };
                let texts: Vec<String> = out.shapes.iter().map(text).collect();
                texts.join("\n")
            };
            let keyboard = shown(doc.find(KEYBOARD).unwrap());
            for line in expected {
                assert!(keyboard.contains(line), "{line}\n{keyboard}");
            }
            assert!(!shown(0).contains("Caps Shift ="));
        }
    }

    #[test]
    fn empty_doc_is_safe() {
        let doc = Doc::parse("");
        assert!(doc.sections.is_empty());
        assert!(doc.find("x").is_none());
    }

    #[test]
    fn renders_without_panic_and_escape_closes() {
        let ctx = egui::Context::default();
        let doc = manual(Lang::Fr);
        let mut state = HelpState::default();
        let mut closed = false;
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        ctx.run_ui(input, |ui| closed = show(ui, doc, &mut state))
            .textures_delta
            .clear();
        assert!(closed);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            show(ui, doc, &mut state);
        })
        .textures_delta
        .clear();
    }
}
