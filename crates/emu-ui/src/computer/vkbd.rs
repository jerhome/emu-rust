//! Virtual keyboard of the frontend (ADR 0015 §7): egui buttons over the running game, the keys a 60 % keyboard
//! lacks (F1–F10, Help, Undo, keypad, arrows). Layouts are data (`data/keyboards/*.toml`). Usable with the mouse
//! (pointer not captured) and the keyboard (arrows / Tab, Enter); later the pad drives the same egui focus.
//! The emulation keeps running. Modifiers are sticky: held until the next key, released on close.

use std::collections::BTreeMap;

use egui::{Align2, Button, Context, Id, RichText, Vec2};
use emu_assets::LocalizedText;
use emu_runtime::{InputBackend, InputFrame, KeyEvent, KeyModifiers, RetroKey};
use serde::Deserialize;

use crate::lang::{self, Lang};
use crate::ui::text;

/// A clicked key stays down this many frames: a press and a release in the same frame may be missed by cores
/// that poll the keyboard state.
const HOLD_FRAMES: u8 = 3;

const ATARI_ST: &str = include_str!("../../data/keyboards/atari_st.toml");
const AMIGA: &str = include_str!("../../data/keyboards/amiga.toml");
const PC: &str = include_str!("../../data/keyboards/pc.toml");
const CPC: &str = include_str!("../../data/keyboards/cpc.toml");
const C64: &str = include_str!("../../data/keyboards/c64.toml");
const ZX_SPECTRUM: &str = include_str!("../../data/keyboards/zx_spectrum.toml");
const ATARI800: &str = include_str!("../../data/keyboards/atari800.toml");
const THOMSON: &str = include_str!("../../data/keyboards/thomson.toml");
const APPLE2: &str = include_str!("../../data/keyboards/apple2.toml");
const X68000: &str = include_str!("../../data/keyboards/x68000.toml");
const MACINTOSH: &str = include_str!("../../data/keyboards/macintosh.toml");

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LayoutKey {
    pub key: RetroKey,
    pub label: LocalizedText,
    pub legends: BTreeMap<String, String>,
    pub width: f32,
    pub gap: f32,
    pub sticky: bool,
}

impl LayoutKey {
    /// Printed on the emulated keyboard for its `layout` (`fr`, `de`), whatever the language of the interface; else the
    /// label, whose words only (« Entrée ») are in that language `l`.
    pub fn legend(&self, layout: &str, l: Lang) -> &str {
        self.legends
            .get(layout)
            .map_or_else(|| l.pick(&self.label), String::as_str)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeyboardLayout {
    pub id: String,
    pub name: String,
    pub rows: Vec<Vec<LayoutKey>>,
    /// Physical key (winit `KeyCode` name) → libretro key name, replacing the positional default
    /// (`keymap::KeyRemap::for_layout` validates and applies it).
    pub remap: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLayout {
    id: String,
    name: String,
    row: Vec<RawRow>,
    #[serde(default)]
    remap: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRow {
    keys: Vec<RawKey>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKey {
    key: String,
    label: RawLabel,
    #[serde(default, rename = "fr")]
    azerty: Option<String>,
    #[serde(default, rename = "de")]
    qwertz: Option<String>,
    #[serde(default)]
    width: Option<f32>,
    #[serde(default)]
    gap: Option<f32>,
    #[serde(default)]
    sticky: bool,
}

/// The same in both languages when it is only a string.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawLabel {
    Same(String),
    Words(LocalizedText),
}

impl From<RawLabel> for LocalizedText {
    fn from(label: RawLabel) -> Self {
        match label {
            RawLabel::Same(text) => Self::same(text),
            RawLabel::Words(words) => words,
        }
    }
}

impl KeyboardLayout {
    /// Built-in layout by id (the name of its file without `.toml`); `None` for an unknown id.
    pub fn load(id: &str) -> Option<Self> {
        let text = match id {
            "atari_st" => ATARI_ST,
            "amiga" => AMIGA,
            "pc" => PC,
            "cpc" => CPC,
            "c64" => C64,
            "zx_spectrum" => ZX_SPECTRUM,
            "atari800" => ATARI800,
            "thomson" => THOMSON,
            "apple2" => APPLE2,
            "x68000" => X68000,
            "macintosh" => MACINTOSH,
            _ => return None,
        };
        match Self::parse(text) {
            Ok(l) => Some(l),
            Err(e) => {
                tracing::error!("invalid layout {id}: {e}");
                None
            }
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: RawLayout = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut rows = Vec::new();
        for row in raw.row {
            let mut keys = Vec::new();
            for k in row.keys {
                let key = RetroKey::from_name(&k.key)
                    .filter(|r| *r != RetroKey::UNKNOWN)
                    .ok_or_else(|| format!("unknown key: {}", k.key))?;
                let width = k.width.unwrap_or(1.0);
                let gap = k.gap.unwrap_or(0.0);
                if !(0.5..=10.0).contains(&width) || !(0.0..=10.0).contains(&gap) {
                    return Err(format!("invalid size: {}", k.key));
                }
                let mut legends = BTreeMap::new();
                for (lang, legend) in [("fr", k.azerty), ("de", k.qwertz)] {
                    if let Some(l) = legend {
                        legends.insert(lang.to_owned(), l);
                    }
                }
                keys.push(LayoutKey {
                    key,
                    label: k.label.into(),
                    legends,
                    width,
                    gap,
                    sticky: k.sticky,
                });
            }
            rows.push(keys);
        }
        Ok(Self {
            id: raw.id,
            name: raw.name,
            rows,
            remap: raw.remap,
        })
    }

    fn row_units(&self) -> f32 {
        self.rows
            .iter()
            .map(|r| r.iter().map(|k| k.width + k.gap).sum::<f32>())
            .fold(1.0, f32::max)
    }
}

/// Legend language for an EmuTOS variant id (`192fr` → `fr`, `192de` / `192sg` → `de`), else `us`.
pub(crate) fn legend_for_variant(variant: Option<&str>) -> &'static str {
    match variant.map(|v| v.trim_start_matches("192")) {
        Some("fr") => "fr",
        Some("de" | "sg") => "de",
        _ => "us",
    }
}

/// Legend language for a keyboard layout value of a core option (`dosbox_pure_keyboard_layout`: `fr` / `be` /
/// `sf` → `fr`, `gr` / `sg` → `de`; `cap32_lang_layout`: `french` → `fr`), else `us`: the virtual keyboard shows
/// what the emulated layout types.
pub(crate) fn legend_for_layout_value(value: &str) -> &'static str {
    match value {
        "fr" | "be" | "sf" | "french" => "fr",
        "gr" | "sg" | "de" | "german" => "de",
        _ => "us",
    }
}

#[derive(Debug)]
pub(crate) struct VirtualKeyboard {
    layout: Option<KeyboardLayout>,
    legend: String,
    open: bool,
    focus_first: bool,
    /// Sticky modifiers currently down.
    sticky: Vec<RetroKey>,
    /// Normal keys down, with the frames left before their release.
    held: Vec<(RetroKey, u8)>,
    events: Vec<KeyEvent>,
}

impl VirtualKeyboard {
    pub fn new(layout_id: &str, legend: &str) -> Self {
        Self {
            layout: KeyboardLayout::load(layout_id),
            legend: legend.to_owned(),
            open: false,
            focus_first: false,
            sticky: Vec::new(),
            held: Vec::new(),
            events: Vec::new(),
        }
    }

    #[cfg(all(test, unix))]
    pub fn layout_id(&self) -> String {
        self.layout
            .as_ref()
            .map_or_else(String::new, |l| l.id.clone())
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_open(&mut self, open: bool) {
        if open == self.open {
            return;
        }
        self.open = open;
        self.focus_first = open;
        if !open {
            self.release_all();
        }
    }

    fn modifiers(&self) -> KeyModifiers {
        let mut bits = 0;
        for k in &self.sticky {
            bits |= match k.name() {
                Some("lshift" | "rshift") => KeyModifiers::SHIFT,
                Some("lctrl" | "rctrl") => KeyModifiers::CTRL,
                Some("lalt" | "ralt") => KeyModifiers::ALT,
                _ => 0,
            };
        }
        KeyModifiers(bits)
    }

    fn push(&mut self, key: RetroKey, down: bool) {
        let modifiers = self.modifiers();
        self.events.push(KeyEvent {
            down,
            key,
            character: 0,
            modifiers,
        });
    }

    /// A key of the layout was activated (click, Enter).
    pub fn activate(&mut self, key: RetroKey, sticky: bool) {
        if sticky {
            if let Some(i) = self.sticky.iter().position(|k| *k == key) {
                self.sticky.remove(i);
                self.push(key, false);
            } else {
                self.sticky.push(key);
                self.push(key, true);
            }
            return;
        }
        if let Some(entry) = self.held.iter_mut().find(|(k, _)| *k == key) {
            entry.1 = HOLD_FRAMES;
            return;
        }
        self.push(key, true);
        self.held.push((key, HOLD_FRAMES));
    }

    /// Everything up (closing, focus lost).
    pub fn release_all(&mut self) {
        for (k, _) in std::mem::take(&mut self.held) {
            self.push(k, false);
        }
        for k in std::mem::take(&mut self.sticky) {
            self.push(k, false);
        }
    }

    /// Draws the keyboard when open; returns `true` when the user closed it.
    pub fn show(&mut self, ctx: &Context) -> bool {
        if !self.open {
            return false;
        }
        let Some(layout) = self.layout.clone() else {
            return false;
        };
        let area = ctx.content_rect();
        let unit = ((area.width() - 40.0) / layout.row_units()).clamp(18.0, 40.0);
        let mut close = false;
        let mut pressed: Vec<(RetroKey, bool)> = Vec::new();
        let legend = self.legend.clone();
        let l = lang::of(ctx);
        egui::Window::new(text::vkbd_title(l, &layout.name))
            .id(Id::unique("virtual-keyboard"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -8.0])
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(3.0);
                for (r, row) in layout.rows.iter().enumerate() {
                    ui.horizontal(|ui| {
                        for (i, k) in row.iter().enumerate() {
                            if k.gap > 0.0 {
                                ui.add_space(k.gap * unit);
                            }
                            let down = self.sticky.contains(&k.key)
                                || self.held.iter().any(|(h, _)| *h == k.key);
                            let resp = ui.add(
                                Button::new(RichText::new(k.legend(&legend, l)).size(unit * 0.38))
                                    .selected(down)
                                    .min_size(Vec2::new(k.width * unit - 3.0, unit * 0.9)),
                            );
                            if r == 0 && i == 0 && std::mem::take(&mut self.focus_first) {
                                resp.request_focus();
                            }
                            if resp.clicked() {
                                pressed.push((k.key, k.sticky));
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if ui.button(text::VKBD_CLOSE.get(l)).clicked() {
                        close = true;
                    }
                    ui.label(RichText::new(text::VKBD_HINT.get(l)).small().weak());
                });
            });
        for (key, sticky) in pressed {
            self.activate(key, sticky);
        }
        if close {
            self.set_open(false);
        }
        close
    }
}

impl InputBackend for VirtualKeyboard {
    fn poll(&mut self, _frame_index: u64, state: &mut InputFrame) {
        state.key_events.append(&mut self.events);
        for k in &self.sticky {
            state.keyboard.set(*k, true);
        }
        let mut released = Vec::new();
        for (k, left) in &mut self.held {
            state.keyboard.set(*k, true);
            *left = left.saturating_sub(1);
            if *left == 0 {
                released.push(*k);
            }
        }
        if released.is_empty() {
            return;
        }
        self.held.retain(|(_, left)| *left > 0);
        // Events of this frame are already delivered: the releases go out with the next poll.
        for k in released {
            self.push(k, false);
        }
        // One-shot modifiers: released after the key they modified.
        if self.held.is_empty() {
            for k in std::mem::take(&mut self.sticky) {
                self.push(k, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> RetroKey {
        RetroKey::from_name(name).unwrap()
    }

    #[test]
    fn atari_st_layout_parses_with_the_missing_keys() {
        let l = KeyboardLayout::load("atari_st").unwrap();
        let all: Vec<&LayoutKey> = l.rows.iter().flatten().collect();
        for name in [
            "f1", "f10", "help", "undo", "kp5", "kp_enter", "up", "lalt", "escape",
        ] {
            assert!(all.iter().any(|k| k.key == key(name)), "{name}");
        }
        let mut seen = std::collections::BTreeSet::new();
        for k in &all {
            assert!(seen.insert(k.key), "doublon {:?}", k.key.name());
        }
        let q = all.iter().find(|k| k.key == key("q")).unwrap();
        assert_eq!(q.legend("fr", Lang::En), "A");
        assert_eq!(q.legend("us", Lang::Fr), "Q");
        assert!(KeyboardLayout::load("amiga").is_some());
        for id in ["zx_spectrum", "atari800", "thomson", "apple2"] {
            assert!(KeyboardLayout::load(id).is_some(), "{id}");
        }
        assert!(KeyboardLayout::load("nope").is_none());
        assert!(
            KeyboardLayout::parse("id='x'\nname='x'\n[[row]]\nkeys=[{key='nope',label='?'}]")
                .is_err()
        );
    }

    /// Design v4.0 §6: PC 102 keys, keypad and F11 / F12 included; `<` of the ISO key is OEM_102 through `[remap]`
    /// while the global positional map keeps LESS (hatari reads it).
    #[test]
    fn pc_layout_has_the_102_keys_and_the_oem_102_remap() {
        use crate::computer::keymap::{KeyRemap, retro_key};
        use winit::keyboard::KeyCode;
        let l = KeyboardLayout::load("pc").unwrap();
        let all: Vec<&LayoutKey> = l.rows.iter().flatten().collect();
        for name in [
            "f11",
            "f12",
            "kp0",
            "kp_enter",
            "numlock",
            "print",
            "scrollock",
            "pause",
            "oem_102",
            "ralt",
        ] {
            assert!(all.iter().any(|k| k.key == key(name)), "{name}");
        }
        let mut seen = std::collections::BTreeSet::new();
        for k in &all {
            assert!(seen.insert(k.key), "doublon {:?}", k.key.name());
        }
        let q = all.iter().find(|k| k.key == key("q")).unwrap();
        assert_eq!(q.legend("fr", Lang::En), "A");
        let remap = KeyRemap::for_layout(&l, &BTreeMap::new());
        assert_eq!(remap.map(KeyCode::IntlBackslash), Some(key("oem_102")));
        assert_eq!(retro_key(KeyCode::IntlBackslash), Some(key("less")));
        assert_eq!(remap.map(KeyCode::KeyQ), Some(key("q")));
    }

    /// Asked to the fonts themselves: a missing glyph shows as an empty square.
    #[test]
    fn every_label_is_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::ui::apply_style(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let font = egui::TextStyle::Button.resolve(&ctx.global_style());
        for id in ["x68000", "macintosh"] {
            let layout = KeyboardLayout::load(id).expect(id);
            for key in layout.rows.iter().flatten() {
                for c in Lang::ALL.iter().flat_map(|l| l.pick(&key.label).chars()) {
                    assert!(ctx.fonts_mut(|f| f.has_glyph(&font, c)), "{id}: {c:?}");
                }
            }
        }
    }

    /// The core reads the right Shift and Control only.
    #[test]
    fn both_shifts_and_controls_reach_the_atari_800() {
        use crate::computer::keymap::KeyRemap;
        use winit::keyboard::KeyCode as K;
        let layout = KeyboardLayout::load("atari800").unwrap();
        let remap = KeyRemap::for_layout(&layout, &BTreeMap::new());
        for (code, name) in [
            (K::ShiftLeft, "rshift"),
            (K::ShiftRight, "rshift"),
            (K::ControlLeft, "rctrl"),
            (K::ControlRight, "rctrl"),
        ] {
            assert_eq!(remap.map(code), Some(key(name)), "{code:?}");
        }
    }

    /// The words printed on some keys are translated; what a key types is not, and follows the emulated layout.
    #[test]
    fn the_language_changes_the_words_only() {
        let l = KeyboardLayout::load("pc").unwrap();
        let shown = |name: &str, layout: &str| {
            let k = l.rows.iter().flatten().find(|k| k.key == key(name));
            Lang::ALL.map(|l| k.unwrap().legend(layout, l).to_owned())
        };
        assert_eq!(shown("return", "fr"), ["Entrée", "Enter"]);
        assert_eq!(shown("backspace", "us"), ["Retour", "Bksp"]);
        assert_eq!(shown("q", "fr"), ["A", "A"]);
        assert_eq!(shown("q", "us"), ["Q", "Q"]);
        for k in l.rows.iter().flatten() {
            for layout in ["fr", "de"] {
                if k.legends.contains_key(layout) {
                    let [fr, en] = Lang::ALL.map(|l| k.legend(layout, l));
                    assert_eq!(fr, en, "{:?}", k.key.name());
                }
            }
        }
    }

    #[test]
    fn legends_follow_the_dos_layout_value() {
        assert_eq!(legend_for_layout_value("fr"), "fr");
        assert_eq!(legend_for_layout_value("be"), "fr");
        assert_eq!(legend_for_layout_value("gr"), "de");
        assert_eq!(legend_for_layout_value("uk"), "us");
        assert_eq!(legend_for_layout_value("us"), "us");
        assert_eq!(legend_for_layout_value("french"), "fr");
        assert_eq!(legend_for_layout_value("english"), "us");
        assert_eq!(legend_for_layout_value("spanish"), "us");
    }

    #[test]
    fn legends_follow_emutos_variant() {
        assert_eq!(legend_for_variant(Some("192fr")), "fr");
        assert_eq!(legend_for_variant(Some("192sg")), "de");
        assert_eq!(legend_for_variant(Some("1024k")), "us");
        assert_eq!(legend_for_variant(None), "us");
    }

    fn poll(v: &mut VirtualKeyboard) -> InputFrame {
        let mut f = InputFrame::default();
        v.poll(0, &mut f);
        f
    }

    #[test]
    fn click_holds_a_few_frames_then_releases() {
        let mut v = VirtualKeyboard::new("atari_st", "fr");
        v.set_open(true);
        v.activate(key("f1"), false);
        let f = poll(&mut v);
        assert_eq!(f.key_events.len(), 1);
        assert!(f.key_events[0].down && f.keyboard.is_pressed(key("f1")));
        assert!(poll(&mut v).keyboard.is_pressed(key("f1")));
        let f = poll(&mut v);
        assert!(f.key_events.is_empty());
        let f = poll(&mut v);
        assert_eq!(f.key_events.len(), 1);
        assert!(!f.key_events[0].down);
        assert!(!f.keyboard.is_pressed(key("f1")));
    }

    #[test]
    fn sticky_modifier_is_one_shot_and_released_on_close() {
        let mut v = VirtualKeyboard::new("atari_st", "us");
        v.set_open(true);
        v.activate(key("lalt"), true);
        v.activate(key("a"), false);
        let f = poll(&mut v);
        assert_eq!(f.key_events.len(), 2);
        assert!(f.key_events[1].modifiers.contains(KeyModifiers::ALT));
        poll(&mut v);
        poll(&mut v);
        let f = poll(&mut v);
        let ups: Vec<_> = f
            .key_events
            .iter()
            .filter(|e| !e.down)
            .map(|e| e.key)
            .collect();
        assert_eq!(ups, vec![key("a"), key("lalt")]);

        v.activate(key("lshift"), true);
        poll(&mut v);
        v.set_open(false);
        let f = poll(&mut v);
        assert_eq!(f.key_events.len(), 1);
        assert!(!f.key_events[0].down && f.key_events[0].key == key("lshift"));
        assert!(!f.keyboard.is_pressed(key("lshift")));
    }
}
