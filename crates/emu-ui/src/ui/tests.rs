use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, Pos2, RawInput, Rect, vec2};
use emu_runtime::{CoreOptionValue, JoypadButton};

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use emu_runtime::DiskSlot;

use super::*;

fn opt(
    key: &str,
    category: Option<&str>,
    values: &[&str],
    current: &str,
    visible: bool,
) -> CoreOption {
    CoreOption {
        key: key.into(),
        label: key.into(),
        info: Some(format!("info {key}")),
        category: category.map(Into::into),
        values: values
            .iter()
            .map(|v| CoreOptionValue {
                value: (*v).into(),
                label: v.to_uppercase(),
            })
            .collect(),
        default: values[0].into(),
        current: current.into(),
        visible,
    }
}

fn cat(key: &str) -> CoreOptionCategory {
    CoreOptionCategory {
        key: key.into(),
        label: format!("Cat {key}"),
        info: None,
    }
}

#[test]
fn capture_outcomes() {
    let hk = Hotkeys::default();
    let mut map = KeyMap::genesis_default();
    assert_eq!(
        apply_capture(&mut map, &hk, KeyCode::Escape, 0, JoypadButton::Up),
        CaptureOutcome::Cancelled
    );
    assert_eq!(
        apply_capture(&mut map, &hk, KeyCode::F2, 0, JoypadButton::Up),
        CaptureOutcome::Refused(HotkeyAction::SaveState)
    );
    assert_eq!(map, KeyMap::genesis_default());
    assert_eq!(
        apply_capture(&mut map, &hk, KeyCode::KeyQ, 0, JoypadButton::Up),
        CaptureOutcome::Bound { moved_from: None }
    );
    assert_eq!(map.keys_for(0, JoypadButton::Up), vec![KeyCode::KeyQ]);
    // KeyJ is MD A (libretro Y): moving it to Start is a conflict, Y loses it.
    assert_eq!(
        apply_capture(&mut map, &hk, KeyCode::KeyJ, 0, JoypadButton::Start),
        CaptureOutcome::Bound {
            moved_from: Some((0, JoypadButton::Y))
        }
    );
    assert!(map.keys_for(0, JoypadButton::Y).is_empty());
    assert_eq!(map.keys_for(0, JoypadButton::Start), vec![KeyCode::KeyJ]);
    assert_eq!(
        apply_capture(&mut map, &hk, KeyCode::Backspace, 0, JoypadButton::Start),
        CaptureOutcome::Cleared
    );
    assert!(map.keys_for(0, JoypadButton::Start).is_empty());
    // Re-binding the same key to the same button is not a conflict.
    apply_capture(&mut map, &hk, KeyCode::KeyT, 1, JoypadButton::A);
    assert_eq!(
        apply_capture(&mut map, &hk, KeyCode::KeyT, 1, JoypadButton::A),
        CaptureOutcome::Bound { moved_from: None }
    );
}

#[test]
fn option_cycling_wraps() {
    let o = opt("k", None, &["a", "b", "c"], "c", true);
    assert_eq!(cycle_value(&o, 1).as_deref(), Some("a"));
    assert_eq!(cycle_value(&o, -1).as_deref(), Some("b"));
    let unknown = opt("k", None, &["a", "b"], "zzz", true);
    assert_eq!(cycle_value(&unknown, 1).as_deref(), Some("b"));
    let mut empty = opt("k", None, &["a"], "a", true);
    empty.values.clear();
    assert_eq!(cycle_value(&empty, 1), None);
}

#[test]
fn options_grouping() {
    let options = vec![
        opt("a", Some("video"), &["x"], "x", true),
        opt("b", None, &["x"], "x", true),
        opt("c", Some("ghost"), &["x"], "x", true),
        opt("d", Some("video"), &["x"], "x", false),
        opt("e", Some("audio"), &["x"], "x", false),
    ];
    let cats = vec![cat("video"), cat("audio")];
    let groups = group_options(&options, &cats);
    let keys: Vec<(String, Vec<&str>)> = groups
        .iter()
        .map(|(t, o)| (t.clone(), o.iter().map(|o| o.key.as_str()).collect()))
        .collect();
    assert_eq!(
        keys,
        vec![
            (
                text::OPTIONS_GENERAL.get(Lang::Fr).to_owned(),
                vec!["b", "c"]
            ),
            ("Cat video".to_owned(), vec!["a"]),
        ]
    );
}

#[test]
fn amiga_main_options_come_first() {
    let options = vec![
        opt("puae_floppy_multidrive", Some("media"), &["x"], "x", true),
        opt("puae_video_standard", Some("video"), &["x"], "x", true),
        opt("puae_other", Some("video"), &["x"], "x", true),
        opt("puae_kickstart", Some("system"), &["x"], "x", true),
        opt("puae_model", Some("system"), &["x"], "x", true),
    ];
    let cats = vec![cat("system"), cat("video"), cat("media")];
    let groups = group_options(&options, &cats);
    assert_eq!(groups[0].0, text::OPTIONS_MAIN.get(Lang::Fr));
    let main: Vec<&str> = groups[0].1.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(
        main,
        [
            "puae_model",
            "puae_kickstart",
            "puae_video_standard",
            "puae_floppy_multidrive"
        ]
    );
    assert_eq!(
        groups.len(),
        2,
        "pinned options are not repeated: {groups:?}"
    );
    assert_eq!(groups[1].1[0].key, "puae_other");
}

#[test]
fn back_navigation() {
    let mut o = Overlay::default();
    o.open(Screen::Keys);
    o.capture = Some(JoypadButton::A);
    o.back();
    assert_eq!(o.screen(), Some(Screen::Keys));
    assert!(o.capture().is_none());
    o.back();
    assert_eq!(o.screen(), Some(Screen::Menu));
    o.back();
    assert!(!o.is_open());
}

#[test]
fn osd_history_is_bounded_recent_first_and_copyable() {
    let now = Instant::now();
    let mut osd = Osd::default();
    for i in 0..12 {
        osd.info(Message::same(format!("msg {i}")), now);
    }
    let texts: Vec<_> = osd.history().map(|e| e.text.clone()).collect();
    assert_eq!(texts.len(), 10);
    assert_eq!(texts[0], "msg 11");
    assert_eq!(texts[9], "msg 2");
    let copied = osd.history_text();
    assert_eq!(copied.lines().count(), 10);
    assert!(copied.lines().next().unwrap().ends_with(" msg 11"));
    // Expired toasts stay in the history.
    osd.prune(now + Duration::from_secs(60));
    assert!(osd.is_empty());
    assert_eq!(osd.history().count(), 10);
}

#[test]
fn a_message_is_shown_in_the_language_of_the_player_and_logged_in_english() {
    use crate::log::{LogBuffer, capture_layer};
    use tracing_subscriber::layer::SubscriberExt as _;
    let now = Instant::now();
    let failure = Message::new(|l| {
        crate::lang::tr!(
            l,
            "Disquette « {d} » illisible",
            "Cannot read \"{d}\"",
            d = "osd-lang"
        )
    });
    let mut osd = Osd::default();
    tracing::subscriber::with_default(tracing_subscriber::registry().with(capture_layer()), || {
        osd.error(failure.clone(), now);
        osd.set_language(Lang::En);
        osd.info(failure, now);
    });
    let texts: Vec<_> = osd.history().map(|e| e.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Cannot read \"osd-lang\"",
            "Disquette « osd-lang » illisible"
        ],
        "what was said stays as it was"
    );
    let logged: Vec<_> = LogBuffer::global()
        .snapshot(0)
        .into_iter()
        .filter(|l| l.message.contains("osd-lang"))
        .map(|l| l.message)
        .collect();
    assert_eq!(logged, ["Cannot read \"osd-lang\""]);
}

#[test]
fn journal_is_a_sub_screen_of_the_menu() {
    let mut o = Overlay::default();
    o.open(Screen::Journal);
    assert_eq!(o.screen(), Some(Screen::Journal));
    o.back();
    assert_eq!(o.screen(), Some(Screen::Menu));
}

#[test]
fn osd_expiry_and_cap() {
    let now = Instant::now();
    let mut osd = Osd::default();
    for i in 0..8 {
        osd.push(
            Message::same(format!("m{i}")),
            OsdLevel::Info,
            Duration::from_millis(1),
            now,
        );
    }
    assert_eq!(osd.len(), 5);
    assert_eq!(osd.next_expiry(), Some(now + Duration::from_secs(1)));
    osd.prune(now + Duration::from_secs(2));
    assert!(osd.is_empty());
}

// Headless egui passes: keyboard navigation works without a window or a pointer.

pub(crate) struct Fixture {
    states_refused: bool,
    ctx: Context,
    config: Config,
    slots: Vec<StateSlot>,
    /// Picture of the state of each slot.
    pictures: Vec<Option<StatePicture>>,
    /// Last pixel of each texture the interface asked for.
    textures: RefCell<HashMap<egui::TextureId, Color32>>,
    options: Vec<CoreOption>,
    categories: Vec<CoreOptionCategory>,
    computer: Option<ComputerView>,
    disks: Option<DisksView>,
    overrides: BTreeMap<String, String>,
    dos: bool,
    hosted: bool,
    eightbit: EightBitView,
    pad_dualshock: Option<bool>,
    pad_names: Vec<(JoypadButton, String)>,
    kept_copy: Option<CopyKind>,
    last_copies: Vec<String>,
    window: egui::Vec2,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let mut slots = vec![StateSlot::Empty; 10];
        slots[0] = SAVED;
        Self {
            ctx: {
                let ctx = Context::default();
                apply_style(&ctx);
                ctx
            },
            config: Config::default(),
            slots,
            pictures: (0..10).map(|_| None).collect(),
            textures: RefCell::default(),
            options: vec![opt(
                "mock_color",
                Some("video"),
                &["red", "green", "blue"],
                "red",
                true,
            )],
            categories: vec![cat("video")],
            computer: None,
            disks: None,
            overrides: BTreeMap::new(),
            dos: false,
            states_refused: false,
            hosted: false,
            eightbit: EightBitView::default(),
            pad_dualshock: None,
            pad_names: Vec::new(),
            kept_copy: None,
            last_copies: Vec::new(),
            window: vec2(800.0, 600.0),
        }
    }

    fn pass(&self, overlay: &mut Overlay, slot: u8, keys: &[Key]) -> Vec<UiAction> {
        self.pass_events(overlay, slot, key_events(keys))
    }

    fn pass_events(&self, overlay: &mut Overlay, slot: u8, events: Vec<Event>) -> Vec<UiAction> {
        self.draw(overlay, &self.data(slot), events).0
    }

    /// One pass on the window: what it asks for, and what is seen on it.
    fn draw(
        &self,
        overlay: &mut Overlay,
        data: &UiData<'_>,
        events: Vec<Event>,
    ) -> (Vec<UiAction>, Seen) {
        let window = Rect::from_min_size(Pos2::ZERO, self.window);
        let raw = RawInput {
            screen_rect: Some(window),
            events,
            ..RawInput::default()
        };
        let mut actions = Vec::new();
        let mut out = self.ctx.run_pass(raw, |ctx| {
            actions = crate::app::game_frame(ctx, overlay, data, None);
        });
        let mut textures = self.textures.borrow_mut();
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas.iter().filter(|d| d.pos.is_none()) {
                let egui::ImageData::Color(image) = &delta.image;
                textures.insert(*id, *image.pixels.last().unwrap());
            }
        }
        out.textures_delta.clear();
        let mut seen = Seen::default();
        for clipped in out.shapes {
            let clip = clipped.clip_rect.intersect(window).expand(1.0);
            seen.add(&clipped.shape, clip, &textures);
        }
        (actions, seen)
    }

    /// Lets the window take its size and a scroll finish; what is then seen.
    fn settled(&self, overlay: &mut Overlay, slot: u8) -> Seen {
        for _ in 0..30 {
            self.pass(overlay, slot, &[]);
        }
        self.draw(overlay, &self.data(slot), Vec::new()).1
    }

    /// `key` pressed until the focus stays where it is or comes back to a row it left. Each row that has the focus must
    /// be entirely visible; what is then seen.
    fn walk(&self, overlay: &mut Overlay, key: Key) -> Vec<(Id, Seen)> {
        let mut rows: Vec<(Id, Seen)> = Vec::new();
        for _ in 0..80 {
            let seen = self.settled(overlay, 0);
            let id = self.ctx.memory(|m| m.focused()).expect("a focused row");
            if rows.iter().any(|(row, _)| *row == id) {
                return rows;
            }
            let row = self.ctx.read_response(id).unwrap();
            assert!(
                row.interact_rect.height() >= row.rect.height() - 1.0,
                "{key:?}, {}, row {}: {seen:?}",
                self.window,
                rows.len()
            );
            rows.push((id, seen));
            self.keys(overlay, 0, &[key]);
        }
        panic!("{key:?}: no end");
    }

    /// One key, the slot it chooses being the one shown next.
    fn choose(&self, overlay: &mut Overlay, slot: &mut u8, key: Key) -> Seen {
        for action in self.keys(overlay, *slot, &[key]) {
            match action {
                UiAction::State(StateAction::SelectSlot(n)) => *slot = n,
                other => panic!("{other:?}"),
            }
        }
        self.settled(overlay, *slot)
    }

    /// The texts painted by a few passes on a screen tall enough for every row to be on it (a label out of view is
    /// not painted), with their position and whether they are drawn weak (grey).
    fn painted(&self, overlay: &mut Overlay) -> Vec<Painted> {
        let data = self.data(0);
        let weak = self.ctx.global_style().visuals.weak_text_color();
        let mut texts = Vec::new();
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 2000.0))),
                ..RawInput::default()
            };
            let mut out = self.ctx.run_pass(raw, |ctx| {
                crate::app::game_frame(ctx, overlay, &data, None);
            });
            out.textures_delta.clear();
            texts.clear();
            for clipped in out.shapes {
                collect_texts(&clipped.shape, weak, &mut texts);
            }
        }
        texts
    }

    pub(crate) fn data(&self, slot: u8) -> UiData<'_> {
        UiData {
            states_refused: self.states_refused,
            game: "jeu",
            core_id: "mock",
            style: PadStyle::Generic,
            config: &self.config,
            slot,
            slots: &self.slots,
            picture: self.pictures[usize::from(slot)].as_ref(),
            options: &self.options,
            categories: &self.categories,
            hosted: self.hosted,
            stats: None,
            now: Instant::now(),
            computer: self.computer.as_ref(),
            disks: self.disks.as_ref(),
            game_scope: false,
            game_overrides: &self.overrides,
            dos: self.dos,
            featured: None,
            soundfont_hint: false,
            eightbit: &self.eightbit,
            pad_dualshock: self.pad_dualshock,
            pad_names: &self.pad_names,
            kept_copy: self.kept_copy,
            last_copies: &self.last_copies,
        }
    }

    /// Sends keys one per pass (focus moves at the end of a pass), returns every action.
    /// The keys pressed on a window just opened (its first passes only measure it).
    /// For the tests with the mock core, which only builds on Unix.
    #[cfg(unix)]
    pub(crate) fn answer(&self, overlay: &mut Overlay, keys: &[Key]) -> Vec<UiAction> {
        self.pass(overlay, 0, &[]);
        self.pass(overlay, 0, &[]);
        self.keys(overlay, 0, keys)
    }

    /// One key, or none, on a screen that shows `data`: what it asks for, and the pictures then seen (size and last
    /// pixel).
    #[cfg(unix)]
    pub(crate) fn press(
        &self,
        overlay: &mut Overlay,
        data: &UiData<'_>,
        key: Option<Key>,
    ) -> (Vec<UiAction>, Vec<(egui::Vec2, Color32)>) {
        let mut actions = self.draw(overlay, data, key_events(key.as_slice())).0;
        let (more, seen) = self.draw(overlay, data, Vec::new());
        actions.extend(more);
        (actions, seen.pictures)
    }

    fn keys(&self, overlay: &mut Overlay, slot: u8, keys: &[Key]) -> Vec<UiAction> {
        let mut all = Vec::new();
        for k in keys {
            all.extend(self.pass(overlay, slot, &[*k]));
            all.extend(self.pass(overlay, slot, &[]));
        }
        all
    }
}

fn key_events(keys: &[Key]) -> Vec<Event> {
    keys.iter()
        .flat_map(|k| {
            [true, false].map(|pressed| Event::Key {
                key: *k,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
        })
        .collect()
}

/// Entirely visible in the window: what a player can read and look at.
#[derive(Debug, Default)]
struct Seen {
    texts: Vec<String>,
    /// Size and last pixel.
    pictures: Vec<(egui::Vec2, Color32)>,
}

impl Seen {
    fn add(
        &mut self,
        shape: &egui::Shape,
        clip: Rect,
        textures: &HashMap<egui::TextureId, Color32>,
    ) {
        if let egui::Shape::Vec(shapes) = shape {
            shapes.iter().for_each(|s| self.add(s, clip, textures));
            return;
        }
        let rect = shape.visual_bounding_rect();
        if !clip.contains_rect(rect) {
            return;
        }
        if let egui::Shape::Text(t) = shape {
            self.texts.push(t.galley.text().to_owned());
        } else if shape.texture_id() != egui::TextureId::default() {
            self.pictures
                .push((rect.size(), textures[&shape.texture_id()]));
        }
    }

    fn says(&self, text: &str) -> bool {
        self.texts.iter().any(|t| t == text)
    }
}

/// 2026-11-19 15:00 UTC.
const SAVED: StateSlot = StateSlot::Saved {
    created_unix: 1_795_100_400,
};

fn picture(width: usize, height: usize, color: Color32) -> Option<StatePicture> {
    Some(StatePicture::from_pixels(egui::ColorImage::filled(
        [width, height],
        color,
    )))
}

#[derive(Debug)]
struct Painted {
    text: String,
    pos: Pos2,
    weak: bool,
}

fn collect_texts(shape: &egui::Shape, weak: egui::Color32, out: &mut Vec<Painted>) {
    match shape {
        egui::Shape::Text(t) => out.push(Painted {
            text: t.galley.text().to_owned(),
            pos: t.pos,
            weak: t.galley.job.sections.iter().all(|s| s.format.color == weak),
        }),
        egui::Shape::Vec(shapes) => {
            for s in shapes {
                collect_texts(s, weak, out);
            }
        }
        _ => {}
    }
}

fn opened(screen: Screen, f: &Fixture) -> Overlay {
    let mut o = Overlay::default();
    o.open(screen);
    // Two empty passes: layout, then focus on the first row.
    f.pass(&mut o, 0, &[]);
    f.pass(&mut o, 0, &[]);
    o
}

/// The footer of the menu, reached with the directions of a pad.
#[test]
fn the_menu_offers_the_other_language() {
    let mut f = Fixture::new();
    for (lang, title) in [(Lang::Fr, "Journal"), (Lang::En, "Log")] {
        f.config.ui.language = Some(lang);
        let mut o = opened(Screen::Menu, &f);
        let mut reached = false;
        for key in [Key::ArrowDown, Key::ArrowLeft].iter().cycle().take(80) {
            let painted = f.painted(&mut o);
            assert!(painted.iter().any(|p| p.text.starts_with(title)));
            let place = painted.iter().find(|p| p.text == "FR / EN").unwrap().pos;
            let focused = f.ctx.memory(|m| m.focused());
            let focused = focused.and_then(|id| f.ctx.read_response(id));
            reached = focused.is_some_and(|r| r.rect.expand(1.0).contains(place));
            if reached {
                break;
            }
            f.keys(&mut o, 0, &[*key]);
        }
        assert!(reached, "{lang:?}");
        assert_eq!(
            f.keys(&mut o, 0, &[Key::Enter]),
            vec![UiAction::SetLanguage(lang.other())]
        );
    }
}

#[test]
fn menu_enter_resumes() {
    let f = Fixture::new();
    let mut o = opened(Screen::Menu, &f);
    assert_eq!(f.keys(&mut o, 0, &[Key::Enter]), vec![UiAction::Resume]);
}

#[test]
fn menu_arrow_down_then_enter_resets() {
    let f = Fixture::new();
    let mut o = opened(Screen::Menu, &f);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::ArrowDown, Key::Enter]),
        vec![UiAction::Reset]
    );
}

#[test]
fn menu_slot_row_steps_with_left_right() {
    let f = Fixture::new();
    let mut o = opened(Screen::Menu, &f);
    let actions = f.keys(
        &mut o,
        0,
        &[Key::ArrowDown, Key::ArrowDown, Key::ArrowRight],
    );
    assert_eq!(actions, vec![UiAction::State(StateAction::SelectSlot(1))]);
    let actions = f.keys(&mut o, 0, &[Key::ArrowLeft]);
    assert_eq!(actions, vec![UiAction::State(StateAction::SelectSlot(9))]);
}

/// DOS (design v4.0 §2.2-§2.3): boot program and reset of the game's changes, keyboard only; the reset asks
/// first and « Non » has the focus.
#[test]
fn dos_menu_entries_by_keyboard() {
    let mut f = Fixture::new();
    f.dos = true;
    f.hosted = true;
    let mut o = opened(Screen::Menu, &f);
    let tabs = [Key::Tab; 5];
    let mut keys = tabs.to_vec();
    keys.push(Key::Enter);
    assert_eq!(f.keys(&mut o, 0, &keys), vec![UiAction::ChangeStartProgram]);
    let mut o = opened(Screen::Menu, &f);
    let mut keys = [Key::Tab; 6].to_vec();
    keys.push(Key::Enter);
    assert!(f.keys(&mut o, 0, &keys).is_empty());
    assert!(o.confirm_dos_reset);
    f.pass(&mut o, 0, &[]);
    // « Non » first.
    assert!(f.keys(&mut o, 0, &[Key::Enter]).is_empty());
    assert!(!o.confirm_dos_reset);
    let mut o = opened(Screen::Menu, &f);
    let mut keys = [Key::Tab; 6].to_vec();
    keys.extend([Key::Enter, Key::Tab, Key::Enter]);
    assert_eq!(f.keys(&mut o, 0, &keys), vec![UiAction::ResetDisks]);
    // Not a DOS game: no such entries.
    let f = Fixture::new();
    let mut o = opened(Screen::Menu, &f);
    let mut keys = tabs.to_vec();
    keys.push(Key::Enter);
    assert!(
        !f.keys(&mut o, 0, &keys)
            .contains(&UiAction::ChangeStartProgram)
    );
}

#[test]
fn featured_options_come_first_under_their_title() {
    let options = vec![
        opt(
            "dosbox_pure_cycles",
            Some("performance"),
            &["auto", "max"],
            "auto",
            true,
        ),
        opt(
            "dosbox_pure_midi",
            Some("audio"),
            &["disabled"],
            "disabled",
            true,
        ),
        opt("dosbox_pure_other", None, &["a"], "a", true),
    ];
    let cats = vec![cat("performance"), cat("audio")];
    let featured = Featured {
        title: Message::same("Réglages DOS"),
        keys: vec![
            "dosbox_pure_midi".into(),
            "dosbox_pure_cycles".into(),
            "absent".into(),
        ],
    };
    let groups = group_options_with(Lang::Fr, &options, &cats, Some(&featured));
    assert_eq!(groups[0].0, "Réglages DOS");
    let keys: Vec<&str> = groups[0].1.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["dosbox_pure_midi", "dosbox_pure_cycles"]);
    // Featured options are not repeated below.
    assert!(
        groups[1..]
            .iter()
            .all(|(_, o)| o.iter().all(|o| !featured.keys.contains(&o.key)))
    );
}

#[test]
fn menu_tab_reaches_save() {
    let f = Fixture::new();
    let mut o = opened(Screen::Menu, &f);
    let actions = f.keys(&mut o, 0, &[Key::Tab, Key::Tab, Key::Tab, Key::Enter]);
    assert_eq!(actions, vec![UiAction::State(StateAction::Save)]);
}

#[test]
fn a_picture_takes_no_step_of_the_keyboard() {
    let mut f = Fixture::new();
    f.pictures[0] = picture(120, 160, Color32::RED);
    let mut o = opened(Screen::Menu, &f);
    let actions = f.keys(&mut o, 0, &[Key::Tab, Key::Tab, Key::Tab, Key::Enter]);
    assert_eq!(actions, vec![UiAction::State(StateAction::Save)]);
}

/// Each in its proportions, as large as 320 x 160 allows.
#[test]
fn the_menu_shows_the_picture_of_the_chosen_slot() {
    let mut f = Fixture::new();
    f.slots = vec![SAVED; 10];
    f.pictures[0] = picture(120, 160, Color32::RED);
    f.pictures[1] = picture(320, 80, Color32::BLUE);
    f.pictures[9] = picture(64, 64, Color32::GREEN);
    let mut o = opened(Screen::Menu, &f);
    let mut slot = 0;
    f.keys(&mut o, slot, &[Key::Tab, Key::Tab]);
    let red = [(vec2(120.0, 160.0), Color32::RED)];
    let blue = [(vec2(320.0, 80.0), Color32::BLUE)];
    let green = [(vec2(160.0, 160.0), Color32::GREEN)];
    assert_eq!(f.settled(&mut o, slot).pictures, red);
    assert_eq!(f.choose(&mut o, &mut slot, Key::ArrowRight).pictures, blue);
    assert_eq!(f.choose(&mut o, &mut slot, Key::ArrowRight).pictures, []);
    assert_eq!(f.choose(&mut o, &mut slot, Key::ArrowLeft).pictures, blue);
    assert_eq!(f.choose(&mut o, &mut slot, Key::ArrowLeft).pictures, red);
    assert_eq!(f.choose(&mut o, &mut slot, Key::ArrowLeft).pictures, green);
}

#[test]
fn the_menu_says_what_the_chosen_slot_holds() {
    for (lang, expected) in [
        (
            Lang::Fr,
            [
                "sauvegardé le 2026-11-19 15:00 (UTC)",
                "sauvegardé le 2026-11-19 15:00 (UTC), pas d'image",
                "illisible",
                "vide",
            ],
        ),
        (
            Lang::En,
            [
                "saved on 2026-11-19 15:00 (UTC)",
                "saved on 2026-11-19 15:00 (UTC), no picture",
                "unreadable",
                "empty",
            ],
        ),
    ] {
        let mut f = Fixture::new();
        f.config.ui.language = Some(lang);
        f.slots[1] = SAVED;
        f.slots[2] = StateSlot::Unreadable;
        f.pictures[0] = picture(120, 160, Color32::RED);
        let mut o = opened(Screen::Menu, &f);
        let mut slot = 0;
        let mut seen = f.choose(&mut o, &mut slot, Key::Tab);
        f.choose(&mut o, &mut slot, Key::Tab);
        for text in expected {
            assert!(seen.says(text), "{text}: {seen:?}");
            let others = expected.iter().filter(|t| **t != text);
            assert_eq!(others.filter(|t| seen.says(t)).count(), 0, "{seen:?}");
            seen = f.choose(&mut o, &mut slot, Key::ArrowRight);
        }
    }
}

const LOW_WINDOWS: [egui::Vec2; 2] = [vec2(800.0, 600.0), vec2(640.0, 480.0)];

/// The longest menu, higher than `window`.
fn long_menu(window: egui::Vec2) -> (Fixture, Overlay) {
    let mut f = computer_fixture();
    f.window = window;
    f.pictures[0] = picture(120, 160, Color32::RED);
    f.eightbit.tape = true;
    f.pad_dualshock = Some(false);
    let mut o = opened(Screen::Menu, &f);
    o.osd.info(Message::same("said"), Instant::now());
    (f, o)
}

/// With Tab, and with the directions, all a pad has.
#[test]
fn the_menu_scrolls_to_the_row_that_has_the_focus() {
    // With its counter of messages, if any.
    let at_the_end = |seen: &Seen| seen.texts.iter().any(|t| t.starts_with("Journal"));
    for window in LOW_WINDOWS {
        for there in [Key::Tab, Key::ArrowDown] {
            let (f, mut o) = long_menu(window);
            assert!(!at_the_end(&f.settled(&mut o, 0)));
            let down = f.walk(&mut o, there);
            // Below « Copier », the buttons of the footer are to its right.
            let beside = f.walk(&mut o, Key::ArrowRight);
            let ends = [down.last().unwrap(), beside.last().unwrap()];
            assert!(
                at_the_end(&ends[usize::from(there == Key::ArrowDown)].1),
                "{there:?} {window}: {ends:?}"
            );
            let mut walks = vec![&down];
            let up;
            if there == Key::ArrowDown {
                up = f.walk(&mut o, Key::ArrowUp);
                assert_eq!(up.last().unwrap().0, down[0].0, "back to the first row");
                walks.push(&up);
            }
            // « Emplacement ».
            let slot = down[2].0;
            for walk in walks {
                let (_, seen) = walk.iter().find(|(id, _)| *id == slot).unwrap();
                assert_eq!(seen.pictures, [(vec2(120.0, 160.0), Color32::RED)]);
                assert!(
                    seen.says("sauvegardé le 2026-11-19 15:00 (UTC)"),
                    "{seen:?}"
                );
            }
        }
    }
}

/// Asked from a menu scrolled down to its state rows.
#[test]
fn the_questions_about_a_state_fit_in_a_low_window() {
    let load = ConfirmLoad {
        slot: 0,
        from_menu: true,
        has_disks: true,
        doubts: OTHER_FILE,
    };
    for window in LOW_WINDOWS {
        for (load, yes) in [(Some(load), "Oui, charger"), (None, "Oui, remplacer")] {
            let (f, mut o) = long_menu(window);
            f.keys(&mut o, 0, &[Key::ArrowDown; 4]);
            f.settled(&mut o, 0);
            match load {
                Some(confirm) => o.ask_load_confirmation(confirm),
                None => o.ask_save_confirmation(0),
            }
            let down = f.walk(&mut o, Key::ArrowDown);
            assert_eq!(down.len(), 2, "« Non », then « Oui »");
            assert!(down[0].1.says("Non") && down[1].1.says(yes), "{down:?}");
            assert_eq!(down[0].1.pictures.len(), 1, "{down:?}");
            let up = f.walk(&mut o, Key::ArrowUp);
            assert_eq!(up.last().unwrap().0, down[0].0);
        }
    }
}

/// The wheel is free to leave the focused row, but the menu opens on it.
#[test]
fn a_menu_opened_again_shows_its_first_row() {
    for window in LOW_WINDOWS {
        let (f, mut o) = long_menu(window);
        assert!(f.settled(&mut o, 0).says("Reprendre"));
        let wheel = vec![
            Event::PointerMoved(egui::pos2(300.0, 200.0)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -10_000.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: egui::MouseWheelSource::Wheel,
            },
        ];
        f.pass_events(&mut o, 0, wheel);
        assert!(!f.settled(&mut o, 0).says("Reprendre"), "{window}");
        o.back();
        assert!(!o.is_open());
        // The game draws no interface: no pass in between.
        o.open(Screen::Menu);
        let seen = f.settled(&mut o, 0);
        assert!(seen.says("Reprendre"), "{window}: {seen:?}");
        assert_eq!(f.keys(&mut o, 0, &[Key::Enter]), vec![UiAction::Resume]);
    }
}

#[test]
fn the_lists_of_the_other_screens_follow_the_directions() {
    let mut f = computer_fixture();
    f.options = (0..40)
        .map(|i| opt(&format!("option {i:02}"), None, &["a", "b"], "a", true))
        .collect();
    f.disks.as_mut().unwrap().addable = (0..40)
        .map(|i| PathBuf::from(format!("Disk {i:02}.st")))
        .collect();
    for window in LOW_WINDOWS {
        f.window = window;
        for (screen, rows) in [
            (Screen::CoreOptions, 40),
            (Screen::Keys, 12),
            (Screen::Disks, 40),
        ] {
            let mut o = opened(screen, &f);
            let down = f.walk(&mut o, Key::ArrowDown);
            assert!(down.len() >= rows, "{screen:?}: {}", down.len());
            let up = f.walk(&mut o, Key::ArrowUp);
            assert!(up.len() >= rows, "{screen:?}: {}", up.len());
        }
    }
}

#[test]
fn keys_screen_enter_starts_capture() {
    let f = Fixture::new();
    let mut o = opened(Screen::Keys, &f);
    // Profile, player, then the first button row (Up).
    f.keys(&mut o, 0, &[Key::ArrowDown, Key::ArrowDown, Key::Enter]);
    assert_eq!(o.capture(), Some((Profile::Core, 0, JoypadButton::Up)));
}

/// The button whose binding row `n` (0: first row of the grid) captures: Down past the profile and player rows,
/// then Enter.
fn captured_by_row(f: &Fixture, n: usize) -> Option<JoypadButton> {
    let mut o = opened(Screen::Keys, f);
    let mut keys = vec![Key::ArrowDown; n + 2];
    keys.push(Key::Enter);
    f.keys(&mut o, 0, &keys);
    o.capture().map(|(_, _, button)| button)
}

#[test]
fn keys_screen_reaches_the_named_buttons_first_and_the_unused_ones_after() {
    let mut f = Fixture::new();
    f.pad_names = vec![
        (JoypadButton::L, "Option 1 (L)".to_owned()),
        (JoypadButton::A, "A".to_owned()),
    ];
    // The pad's own order among the named buttons (A before L), then the first unused one, still re-bindable.
    assert_eq!(captured_by_row(&f, 0), Some(JoypadButton::A));
    assert_eq!(captured_by_row(&f, 1), Some(JoypadButton::L));
    assert_eq!(captured_by_row(&f, 2), Some(JoypadButton::Up));
}

fn handy_names() -> Vec<(JoypadButton, String)> {
    [
        (JoypadButton::Up, "D-Pad Up"),
        (JoypadButton::Down, "D-Pad Down"),
        (JoypadButton::Left, "D-Pad Left"),
        (JoypadButton::Right, "D-Pad Right"),
        (JoypadButton::B, "B"),
        (JoypadButton::A, "A"),
        (JoypadButton::L, "Option 1"),
        (JoypadButton::R, "Option 2"),
        (JoypadButton::Start, "Pause"),
        (JoypadButton::Select, "Rotate screen"),
    ]
    .into_iter()
    .map(|(b, n)| (b, n.to_owned()))
    .collect()
}

/// The labels of the first column of the keys grid, top to bottom: from its first row (Up) to the hint under it,
/// which is in the same column (the binding buttons are in the second one).
fn key_labels(painted: &[Painted]) -> Vec<&Painted> {
    let is_up = |p: &&Painted| p.text == "Haut" || p.text.starts_with("Haut —");
    let column = painted
        .iter()
        .find(is_up)
        .map(|p| p.pos.x)
        .expect("first row of the grid painted");
    let mut labels: Vec<&Painted> = painted
        .iter()
        .filter(|p| (p.pos.x - column).abs() < 1.0)
        .collect();
    labels.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
    labels
        .into_iter()
        .skip_while(|p| !is_up(p))
        .take_while(|p| p.text != text::KEYS_HINT.get(Lang::Fr))
        .collect()
}

#[test]
fn keys_screen_shows_the_names_of_handy_then_the_unused_buttons_in_grey() {
    let mut f = Fixture::new();
    f.pad_names = handy_names();
    let mut o = opened(Screen::Keys, &f);
    let painted = f.painted(&mut o);
    let labels = key_labels(&painted);
    let texts: Vec<&str> = labels.iter().map(|p| p.text.as_str()).collect();
    let at = |text: &str| {
        texts
            .iter()
            .position(|t| *t == text)
            .unwrap_or_else(|| panic!("« {text} » in {texts:?}"))
    };
    let named = [
        "Haut — D-Pad Up",
        "A",
        "B",
        "L — Option 1",
        "R — Option 2",
        "Start — Pause",
        "Select — Rotate screen",
    ];
    let header = at(text::KEYS_UNUSED_BY_CORE.get(Lang::Fr));
    for label in named {
        assert!(
            at(label) < header,
            "« {label} » above the header: {texts:?}"
        );
        assert!(!labels[at(label)].weak, "« {label} » not grey");
    }
    assert!(!texts.contains(&"A — A"), "{texts:?}");
    assert!(!labels[header].weak, "the header is not grey");
    let unused = ["X", "Y", "L2", "R2", "L3", "R3"];
    assert_eq!(&texts[header + 1..], unused, "{texts:?}");
    for label in unused {
        assert!(labels[at(label)].weak, "« {label} » grey");
    }
}

#[test]
fn keys_screen_without_names_is_unchanged() {
    let f = Fixture::new();
    let mut o = opened(Screen::Keys, &f);
    let painted = f.painted(&mut o);
    let texts: Vec<&str> = key_labels(&painted)
        .iter()
        .map(|p| p.text.as_str())
        .collect();
    let expected: Vec<&str> = PadStyle::Generic
        .buttons()
        .iter()
        .map(|b| PadStyle::Generic.button_name(Lang::Fr, *b))
        .collect();
    assert_eq!(texts, expected);
    assert!(
        painted
            .iter()
            .all(|p| p.text != text::KEYS_UNUSED_BY_CORE.get(Lang::Fr))
    );
    assert!(key_labels(&painted).iter().all(|p| !p.weak));
}

#[test]
fn keys_screen_switches_player() {
    let f = Fixture::new();
    let mut o = opened(Screen::Keys, &f);
    f.keys(&mut o, 0, &[Key::ArrowDown, Key::ArrowRight]);
    assert_eq!(o.port, 1);
    f.keys(&mut o, 0, &[Key::ArrowUp, Key::ArrowRight]);
    assert_eq!(o.profile, Profile::Default);
}

#[test]
fn options_screen_right_sets_next_value() {
    let f = Fixture::new();
    let mut o = opened(Screen::CoreOptions, &f);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::ArrowRight]),
        vec![UiAction::SetOption {
            key: "mock_color".into(),
            value: "green".into()
        }]
    );
}

#[test]
fn locked_config_needs_confirmation_to_unlock() {
    let mut f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "video = [[[").unwrap();
    f.config = Config::load_or_default(&path);
    let mut o = opened(Screen::CoreOptions, &f);
    // Focus starts on the option row; the scope row then the unlock button are above it.
    let actions = f.keys(&mut o, 0, &[Key::ArrowUp, Key::ArrowUp, Key::Enter]);
    assert!(actions.is_empty());
    assert!(o.confirm_unlock);
    let actions = f.keys(&mut o, 0, &[Key::Tab, Key::Enter]);
    assert!(actions.contains(&UiAction::UnlockConfig), "{actions:?}");
}

#[test]
fn capture_refuses_modifiers() {
    let hk = Hotkeys::default();
    let mut map = KeyMap::genesis_default();
    for key in [
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::AltLeft,
        KeyCode::AltRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ] {
        assert_eq!(
            apply_capture(&mut map, &hk, key, 0, JoypadButton::A),
            CaptureOutcome::RefusedModifier
        );
    }
    assert!(!map.binds_modifier());
    map.bind(KeyCode::AltLeft, 0, JoypadButton::A);
    assert!(map.binds_modifier());
}

fn computer_fixture() -> Fixture {
    let mut f = Fixture::new();
    f.computer = Some(ComputerView {
        mode: KeyboardMode::Keyboard,
        auto_capture: true,
        sensitivity: 1.0,
        host_key: KeyCode::ControlRight,
    });
    f.disks = Some(DisksView {
        slots: vec![
            DiskSlot {
                index: 0,
                label: "Disque A".into(),
                path: None,
            },
            DiskSlot {
                index: 1,
                label: "Disque B".into(),
                path: None,
            },
        ],
        current: Some(0),
        other_drive: None,
        addable: vec![PathBuf::from("/jeux/extra.st")],
        can_reset: true,
        added: Vec::new(),
        orphans: None,
        disc: false,
    });
    f
}

/// Every screen of the game follows the language, except what the core says: its options stay as they are.
#[test]
fn the_screens_of_a_game_follow_the_language_and_leave_the_words_of_the_core() {
    let mut f = computer_fixture();
    for slot in &mut f.disks.as_mut().unwrap().slots {
        slot.label = format!("Disk {}", slot.index + 1);
    }
    let french =
        |text: &str| text.contains(" :") || text.chars().any(|c| "àâçéèêëîïôùûœÀÉÈÊ«»".contains(c));
    for screen in [
        Screen::Menu,
        Screen::Keys,
        Screen::CoreOptions,
        Screen::Disks,
        Screen::Computer,
    ] {
        let [fr, en] = Lang::ALL.map(|lang| {
            f.config.ui.language = Some(lang);
            let mut o = opened(screen, &f);
            let painted = f.painted(&mut o);
            painted.into_iter().map(|p| p.text).collect::<Vec<_>>()
        });
        assert!(fr.iter().any(|t| french(t)), "{screen:?}: {fr:?}");
        let left: Vec<_> = en.iter().filter(|t| french(t)).collect();
        assert!(left.is_empty(), "{screen:?}: {left:?}");
        let said = |texts: &[String], what: &str| texts.iter().any(|t| t.contains(what));
        if screen == Screen::CoreOptions {
            for word in ["mock_color", "RED"] {
                assert!(said(&fr, word) && said(&en, word), "{word}: {fr:?} {en:?}");
            }
        }
        if screen == Screen::Disks {
            assert!(said(&fr, "Disque 1") && said(&en, "Disk 1"), "{en:?}");
        }
    }
}

#[test]
fn disc_systems_say_cd() {
    assert_eq!(text::disks_menu(true).get(Lang::Fr), "CD…");
    assert_eq!(text::disks_menu(false), text::DISKS);
    assert_eq!(text::disks_title(true).get(Lang::Fr), "CD");
    assert_eq!(
        text::disks_none(true).get(Lang::Fr),
        "Aucun CD dans la liste."
    );
    let slot = |index, label: &str| DiskSlot {
        index,
        label: label.to_owned(),
        path: None,
    };
    let (cd, disk) = (slot(1, "Disc 2"), slot(0, "A"));
    for (l, two, one) in [
        (Lang::Fr, "CD 2/2 : Disc 2", "Disquette 1/1 : A"),
        (Lang::En, "CD 2/2: Disc 2", "Disk 1/1: A"),
    ] {
        assert_eq!(text::media_inserted(l, true, &cd, 2), two);
        assert_eq!(text::media_inserted(l, false, &disk, 1), one);
    }
    assert!(!text::disks_hint(true).get(Lang::Fr).contains("disquette"));
    assert!(!text::disks_hint(true).get(Lang::En).contains("disk"));
}

#[test]
fn featured_sections_have_short_titles() {
    assert_eq!(
        text::featured_title(Lang::Fr, "Sega - Mega-CD - Sega CD"),
        "Réglages Mega CD"
    );
    assert_eq!(
        text::featured_title(Lang::Fr, "Nintendo - Game Boy Advance"),
        "Réglages GBA"
    );
    assert_eq!(text::featured_title(Lang::Fr, "Sega - 32X"), "Réglages 32X");
    assert_eq!(text::featured_title(Lang::Fr, "DOS"), "Réglages DOS");
}

#[test]
fn computer_menu_lists_disks_and_virtual_keyboard() {
    let f = computer_fixture();
    let mut o = opened(Screen::Menu, &f);
    // Resume, reset, slot, save, load (disabled), then Disquettes.
    let actions = f.keys(
        &mut o,
        0,
        &[Key::Tab, Key::Tab, Key::Tab, Key::Tab, Key::Tab, Key::Enter],
    );
    assert_eq!(actions, vec![UiAction::Open(Screen::Disks)]);
    let actions = f.keys(&mut o, 0, &[Key::Tab, Key::Enter]);
    assert_eq!(actions, vec![UiAction::ToggleVirtualKeyboard]);
    // Consoles: no such entries.
    let plain = Fixture::new();
    let mut o = opened(Screen::Menu, &plain);
    let actions = plain.keys(
        &mut o,
        0,
        &[Key::Tab, Key::Tab, Key::Tab, Key::Tab, Key::Tab, Key::Enter],
    );
    assert_eq!(actions, vec![UiAction::Open(Screen::Keys)]);
}

#[test]
fn disks_screen_inserts_adds_and_confirms_reset() {
    let f = computer_fixture();
    let mut o = opened(Screen::Disks, &f);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Enter]),
        vec![UiAction::InsertDisk(0)]
    );
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::InsertDisk(1)]
    );
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::AddDisk(PathBuf::from("/jeux/extra.st"))]
    );
    // Eject, then « Réinitialiser » asks first; the safe answer has the focus.
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::EjectDisk]
    );
    assert!(f.keys(&mut o, 0, &[Key::Tab, Key::Enter]).is_empty());
    assert!(o.confirm_reset);
    f.pass(&mut o, 0, &[]);
    assert!(f.keys(&mut o, 0, &[Key::Enter]).is_empty());
    assert!(!o.confirm_reset);
    o.confirm_reset = true;
    o.focus_first = true;
    f.pass(&mut o, 0, &[]);
    f.pass(&mut o, 0, &[]);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::ResetDisks]
    );
}

/// The first row is the first drive: the focus goes to the next one, and never stops on it.
#[test]
fn the_disk_of_the_other_drive_is_named_and_cannot_be_chosen() {
    let mut f = computer_fixture();
    let disks = f.disks.as_mut().unwrap();
    (disks.current, disks.other_drive) = (Some(1), Some(0));
    for (lang, expected) in [
        (Lang::Fr, "1. Disque A  (déjà dans l'autre lecteur)"),
        (Lang::En, "1. Disque A  (already in the other drive)"),
    ] {
        f.config.ui.language = Some(lang);
        let mut o = opened(Screen::Disks, &f);
        let texts: Vec<_> = f.painted(&mut o).into_iter().map(|p| p.text).collect();
        assert!(texts.iter().any(|t| t == expected), "{texts:?}");
    }
    let mut o = opened(Screen::Disks, &f);
    let chosen = f.keys(&mut o, 0, &[Key::Enter]);
    assert_eq!(chosen, vec![UiAction::InsertDisk(1)]);
    // Back from the last row to the first: it is not on the way.
    let mut back = opened(Screen::Disks, &f);
    let first = f.keys(&mut back, 0, &[Key::ArrowUp, Key::ArrowUp, Key::Enter]);
    assert!(!first.contains(&UiAction::InsertDisk(0)), "{first:?}");
    // Alone in the first drive: the focus is still somewhere.
    let disks = f.disks.as_mut().unwrap();
    disks.slots.truncate(1);
    (disks.current, disks.addable) = (None, Vec::new());
    let mut o = opened(Screen::Disks, &f);
    assert_eq!(f.keys(&mut o, 0, &[Key::Enter]), vec![UiAction::Back]);
}

/// Without a disk menu, the copy of the game is reset from the menu; « Non » has the focus.
#[test]
fn the_menu_resets_a_copy_without_a_disk_menu() {
    let five_tabs = [Key::Tab; 5];
    let mut entry = five_tabs.to_vec();
    entry.push(Key::Enter);
    let lost = "Ce que le jeu y a écrit sera perdu";
    let added = "y compris sur les disquettes ajoutées";
    let were_computer = "Les états sauvegardés quand cette machine était un ordinateur, s'il y en a, ne se \
                         chargeront plus.";
    let states = "Les états sauvegardés faits avec cette copie ne se chargeront plus.";
    for (kind, label, yes, confirm, states_lost) in [
        (
            CopyKind::Computer,
            "Réinitialiser les disquettes…",
            "Oui, réinitialiser",
            lost,
            true,
        ),
        (
            CopyKind::Cartridge,
            "Repartir du fichier d'origine…",
            "Oui, repartir de l'original",
            lost,
            false,
        ),
        (
            CopyKind::Official,
            "Réinitialiser les disquettes…",
            "Oui, réinitialiser",
            "disquettes de sauvegarde créées par le core",
            false,
        ),
    ] {
        let mut f = Fixture::new();
        f.hosted = true;
        f.kept_copy = Some(kind);
        let mut o = opened(Screen::Menu, &f);
        assert!(
            f.painted(&mut o).iter().any(|p| p.text == label),
            "{kind:?}"
        );
        assert!(f.keys(&mut o, 0, &entry).is_empty(), "{kind:?}");
        let texts: Vec<_> = f.painted(&mut o).into_iter().map(|p| p.text).collect();
        let said = |what: &str| texts.iter().any(|t| t.contains(what));
        assert!(said(confirm) && said(yes), "{kind:?}: {texts:?}");
        assert_eq!(said(states), states_lost, "{kind:?}: {texts:?}");
        assert_eq!(
            said(added),
            kind == CopyKind::Computer,
            "{kind:?}: {texts:?}"
        );
        assert_eq!(
            said(were_computer),
            kind == CopyKind::Cartridge,
            "{kind:?}: {texts:?}"
        );
        // A title, and what happens to the game.
        assert!(
            texts.iter().any(|t| t == label.trim_end_matches('…')),
            "{kind:?}: {texts:?}"
        );
        assert!(
            said("Le jeu redémarre") || said("le jeu redémarré"),
            "{kind:?}: {texts:?}"
        );
        // « Non », the safe answer.
        assert!(f.keys(&mut o, 0, &[Key::Enter]).is_empty(), "{kind:?}");
        assert!(!f.painted(&mut o).iter().any(|p| p.text == yes));
        let mut o = opened(Screen::Menu, &f);
        f.keys(&mut o, 0, &entry);
        assert_eq!(
            f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
            vec![UiAction::ResetDisks]
        );
        // Escape, or B of the pad, closes the question only.
        let mut o = opened(Screen::Menu, &f);
        f.keys(&mut o, 0, &entry);
        o.back();
        assert_eq!(o.screen(), Some(Screen::Menu));
        assert!(!f.painted(&mut o).iter().any(|p| p.text == yes));
    }
    // A disk menu that resets has the entry; the menu does not repeat it.
    let mut f = computer_fixture();
    f.kept_copy = Some(CopyKind::Computer);
    let mut o = opened(Screen::Menu, &f);
    let label = "Réinitialiser les disquettes…";
    assert!(!f.painted(&mut o).iter().any(|p| p.text == label));
    // Its question is the one of the machine.
    let mut o = opened(Screen::Disks, &f);
    o.confirm_reset = true;
    assert!(f.painted(&mut o).iter().any(|p| p.text.contains(states)));
    // A disk menu that cannot reset (cartridge): the entry stays in the menu.
    f.kept_copy = Some(CopyKind::Cartridge);
    f.disks.as_mut().unwrap().can_reset = false;
    let mut o = opened(Screen::Menu, &f);
    let back_to_original = "Repartir du fichier d'origine…";
    assert!(f.painted(&mut o).iter().any(|p| p.text == back_to_original));
}

/// A copy whose original is not known, removed from the list or taken back: every question before a reset names it, « Non » first.
#[test]
fn a_reset_names_the_copies_that_may_be_the_only_ones() {
    let one = "« Extra.st » sera effacée aussi. Son fichier d'origine n'est pas connu : cette copie est peut-être la \
               seule.";
    let two = "« Extra.st » et « B.st » seront effacées aussi. Leurs fichiers d'origine ne sont pas connus : ces \
               copies sont peut-être les seules.";
    let english = text::last_copies_lost(crate::lang::Lang::En, &["Extra.st".into()]);
    assert!(english.starts_with("“Extra.st” will be erased too."));
    type Ask = fn(&mut Overlay);
    let asked: [(Screen, bool, Ask); 3] = [
        (Screen::Menu, false, |o| o.confirm_reset = true),
        (Screen::Menu, true, |o| o.confirm_dos_reset = true),
        (Screen::Disks, false, |o| o.confirm_reset = true),
    ];
    for (screen, dos, ask) in asked {
        let mut f = computer_fixture();
        f.hosted = true;
        f.dos = dos;
        f.kept_copy = (!dos).then_some(CopyKind::Computer);
        let told = |f: &Fixture, what: &str| {
            let mut o = opened(screen, f);
            ask(&mut o);
            f.painted(&mut o).iter().any(|p| p.text.contains(what))
        };
        assert!(!told(&f, "peut-être"), "{screen:?} {dos}: nothing to say");
        f.last_copies = vec!["Extra\u{202E}.st".into()];
        assert!(told(&f, "Extra\u{FFFD}.st"), "{screen:?} {dos}: cleaned");
        f.last_copies = vec!["Extra.st".into()];
        assert!(told(&f, one), "{screen:?} {dos}");
        f.last_copies = vec!["Extra.st".into(), "B.st".into()];
        assert!(told(&f, two), "{screen:?} {dos}");
        for (keys, wanted) in [
            (vec![Key::Enter], Vec::new()),
            (vec![Key::Tab, Key::Enter], vec![UiAction::ResetDisks]),
        ] {
            let mut o = opened(screen, &f);
            ask(&mut o);
            o.focus_first = true;
            f.pass(&mut o, 0, &[]);
            f.pass(&mut o, 0, &[]);
            assert_eq!(f.keys(&mut o, 0, &keys), wanted, "{screen:?} {dos}");
        }
    }
}

#[test]
fn back_from_computer_screens_goes_to_menu() {
    let mut o = Overlay::default();
    for screen in [Screen::Disks, Screen::Computer] {
        o.open(screen);
        o.back();
        assert_eq!(o.screen(), Some(Screen::Menu));
    }
    o.open(Screen::Disks);
    o.confirm_reset = true;
    o.back();
    assert_eq!(o.screen(), Some(Screen::Disks));
    assert!(!o.confirm_reset);
}

#[test]
fn computer_screen_steps_values() {
    let f = computer_fixture();
    let mut o = opened(Screen::Computer, &f);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::ArrowRight]),
        vec![UiAction::ToggleKeyboardMode]
    );
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::ArrowRight]),
        vec![UiAction::SetAutoCapture(false)]
    );
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::ArrowLeft]),
        vec![UiAction::StepSensitivity(-1)]
    );
}

#[test]
fn options_scope_row_switches_to_this_game() {
    let f = Fixture::new();
    let mut o = opened(Screen::CoreOptions, &f);
    let actions = f.keys(&mut o, 0, &[Key::ArrowUp, Key::ArrowRight]);
    assert_eq!(actions, vec![UiAction::SetGameScope(true)]);
}

const OTHER_FILE: StateDoubts = StateDoubts {
    other_content: true,
    other_disks: false,
};

fn slot_fixture_menu(f: &Fixture, confirm: ConfirmLoad) -> Overlay {
    let mut o = Overlay::default();
    o.open(Screen::Menu);
    o.ask_load_confirmation(confirm);
    f.pass(&mut o, 0, &[]);
    f.pass(&mut o, 0, &[]);
    o
}

#[test]
fn state_confirmation_defaults_to_no() {
    let f = Fixture::new();
    let confirm = ConfirmLoad {
        slot: 0,
        from_menu: true,
        has_disks: true,
        doubts: OTHER_FILE,
    };
    // From the menu: Enter on the focused « Non » goes back to the menu, nothing loaded.
    let mut o = slot_fixture_menu(&f, confirm);
    assert!(f.keys(&mut o, 0, &[Key::Enter]).is_empty());
    assert_eq!(o.confirm_load, None);
    assert_eq!(o.screen(), Some(Screen::Menu));
    // Then the menu is back, its first row focused.
    assert_eq!(f.keys(&mut o, 0, &[Key::Enter]), vec![UiAction::Resume]);
    // « Oui, charger » is one row below.
    let mut o = slot_fixture_menu(&f, confirm);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::State(StateAction::ConfirmLoad(0))]
    );
    // From a shortcut: « Non » resumes the game.
    let mut o = slot_fixture_menu(
        &f,
        ConfirmLoad {
            from_menu: false,
            ..confirm
        },
    );
    assert_eq!(f.keys(&mut o, 0, &[Key::Enter]), vec![UiAction::Resume]);
}

#[test]
fn the_question_before_loading_shows_the_state() {
    let mut f = Fixture::new();
    f.pictures[0] = picture(120, 160, Color32::RED);
    let confirm = ConfirmLoad {
        slot: 0,
        from_menu: true,
        has_disks: true,
        doubts: OTHER_FILE,
    };
    let mut o = slot_fixture_menu(&f, confirm);
    let seen = f.settled(&mut o, 0);
    assert!(seen.says("Charger cet état ?"), "{seen:?}");
    assert!(
        seen.says("sauvegardé le 2026-11-19 15:00 (UTC)"),
        "{seen:?}"
    );
    assert_eq!(seen.pictures, [(vec2(120.0, 160.0), Color32::RED)]);
}

/// The menu, asking whether to replace the state of slot 3.
fn asked_to_replace(f: &Fixture) -> Overlay {
    let mut o = opened(Screen::Menu, f);
    o.ask_save_confirmation(3);
    f.settled(&mut o, 3);
    o
}

#[test]
fn the_question_before_replacing_shows_what_would_be_lost() {
    for (lang, expected, unreadable) in [
        (
            Lang::Fr,
            [
                "Remplacer cet état ?",
                "État 3 : il sera remplacé par la partie en cours.",
                "Non",
                "Oui, remplacer",
                "sauvegardé le 2026-11-19 15:00 (UTC)",
            ],
            "illisible",
        ),
        (
            Lang::En,
            [
                "Replace this state?",
                "State 3: it will be replaced with the current game.",
                "No",
                "Yes, replace",
                "saved on 2026-11-19 15:00 (UTC)",
            ],
            "unreadable",
        ),
    ] {
        let mut f = Fixture::new();
        f.config.ui.language = Some(lang);
        f.slots[3] = SAVED;
        f.pictures[3] = picture(120, 160, Color32::BLUE);
        let mut o = asked_to_replace(&f);
        let seen = f.settled(&mut o, 3);
        for text in expected {
            assert!(seen.says(text), "{text}: {seen:?}");
        }
        assert_eq!(seen.pictures, [(vec2(120.0, 160.0), Color32::BLUE)]);
        f.slots[3] = StateSlot::Unreadable;
        f.pictures[3] = None;
        assert!(f.settled(&mut o, 3).says(unreadable));
    }
}

#[test]
fn replacing_a_state_defaults_to_no() {
    let mut f = Fixture::new();
    f.slots[3] = SAVED;
    let menu_again = |mut o: Overlay| {
        assert_eq!(o.screen(), Some(Screen::Menu));
        assert!(!f.settled(&mut o, 3).says("Remplacer cet état ?"));
        // Its first row has the focus.
        assert_eq!(f.keys(&mut o, 3, &[Key::Enter]), vec![UiAction::Resume]);
    };
    let mut o = asked_to_replace(&f);
    assert!(f.keys(&mut o, 3, &[Key::Enter]).is_empty());
    menu_again(o);
    let mut o = asked_to_replace(&f);
    o.back();
    menu_again(o);
    let mut o = asked_to_replace(&f);
    assert_eq!(
        f.keys(&mut o, 3, &[Key::Tab, Key::Enter]),
        vec![UiAction::State(StateAction::ConfirmSave(3))]
    );
    menu_again(o);
    // Opened again: the question is forgotten.
    let mut o = asked_to_replace(&f);
    o.open(Screen::Menu);
    menu_again(o);
}

/// One question, whatever the number of reasons to ask it.
#[test]
fn a_state_confirmation_says_every_risk_at_once() {
    let said = |other_content, other_disks| {
        text::state_confirm(
            Lang::Fr,
            &ConfirmLoad {
                slot: 2,
                from_menu: true,
                has_disks: true,
                doubts: StateDoubts {
                    other_content,
                    other_disks,
                },
            },
        )
    };
    let (name, disks) = (
        "autre fichier du même nom",
        "d'autres disquettes que celles de la partie",
    );
    assert!(said(true, false).contains(name) && !said(true, false).contains(disks));
    assert!(!said(false, true).contains(name) && said(false, true).contains(disks));
    assert!(said(true, true).contains(name) && said(true, true).contains(disks));
    assert!(said(true, true).starts_with("État 2 : "));
}

#[test]
fn starting_over_says_what_becomes_of_the_states() {
    assert!(
        text::DISKS_RESET_CONFIRM
            .get(Lang::Fr)
            .contains("sauvegardes d'état faites avant")
    );
}

#[test]
fn back_cancels_a_state_confirmation() {
    let confirm = ConfirmLoad {
        slot: 3,
        from_menu: true,
        has_disks: false,
        doubts: OTHER_FILE,
    };
    let mut o = Overlay::default();
    o.open(Screen::Menu);
    o.ask_load_confirmation(confirm);
    o.back();
    assert_eq!(o.screen(), Some(Screen::Menu));
    assert_eq!(o.confirm_load, None);
    o.ask_load_confirmation(ConfirmLoad {
        from_menu: false,
        ..confirm
    });
    o.back();
    assert!(!o.is_open());
}

fn added_fixture() -> Fixture {
    let mut f = computer_fixture();
    let disks = f.disks.as_mut().unwrap();
    disks.addable.clear();
    disks.can_reset = false;
    disks.added = vec![AddedDiskView {
        copy: PathBuf::from("/s/hatari/Jeu.disks/Extra.st"),
        name: "Extra.st".into(),
        size: 737_280,
        modified: None,
        source_missing: true,
        inserted: false,
    }];
    disks.orphans = Some(vec![
        OrphanCopy {
            name: "02 Extra.st".into(),
            kind: emu_runtime::OrphanKind::Copy,
            size: 737_280,
            modified: None,
        },
        OrphanCopy {
            name: "Jeu.m3u".into(),
            kind: emu_runtime::OrphanKind::StalePlaylist,
            size: 20,
            modified: None,
        },
    ]);
    f
}

#[test]
fn added_disk_can_be_removed_with_or_without_its_copy() {
    let f = added_fixture();
    let copy = PathBuf::from("/s/hatari/Jeu.disks/Extra.st");
    let mut o = opened(Screen::Disks, &f);
    // Slots A, B, then the added disk opens its dialog.
    assert!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Tab, Key::Enter])
            .is_empty()
    );
    assert_eq!(o.disk_forget.as_ref(), Some(&copy));
    f.pass(&mut o, 0, &[]);
    // « Annuler » has the focus.
    assert!(f.keys(&mut o, 0, &[Key::Enter]).is_empty());
    assert_eq!(o.disk_forget, None);
    o.disk_forget = Some(copy.clone());
    o.focus_first = true;
    f.pass(&mut o, 0, &[]);
    f.pass(&mut o, 0, &[]);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::ForgetDisk {
            copy: copy.clone(),
            delete: false
        }]
    );
    // Deleting the copy asks again, « Non » first.
    o.disk_forget = Some(copy.clone());
    o.focus_first = true;
    f.pass(&mut o, 0, &[]);
    f.pass(&mut o, 0, &[]);
    assert!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Tab, Key::Enter])
            .is_empty()
    );
    assert!(o.disk_delete_confirm);
    f.pass(&mut o, 0, &[]);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::ForgetDisk { copy, delete: true }]
    );
    // Back closes the confirmation, then the dialog, then the screen.
    o.back();
    assert!(!o.disk_delete_confirm);
    o.back();
    assert_eq!(o.disk_forget, None);
    assert_eq!(o.screen(), Some(Screen::Disks));
}

#[test]
fn clean_dialog_deletes_only_checked_rows() {
    let f = added_fixture();
    let mut o = opened(Screen::Disks, &f);
    // Slots A, B, added disk, eject, then « Nettoyer les copies… ».
    let actions = f.keys(
        &mut o,
        0,
        &[Key::Tab, Key::Tab, Key::Tab, Key::Tab, Key::Enter],
    );
    assert!(actions.is_empty(), "{actions:?}");
    assert_eq!(o.clean, Some(CleanDialog::default()));
    f.pass(&mut o, 0, &[]);
    // Nothing checked: the delete row is disabled, Tab goes from the first check box to « Reprendre ».
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::AdoptOrphan("02 Extra.st".into())]
    );
    // Check the playlist only (Space on the check box), then delete.
    let actions = f.keys(&mut o, 0, &[Key::Tab, Key::Space]);
    assert!(actions.is_empty());
    let clean = o.clean.clone().unwrap();
    assert_eq!(
        clean.selected.iter().cloned().collect::<Vec<_>>(),
        vec!["Jeu.m3u".to_owned()]
    );
    assert!(f.keys(&mut o, 0, &[Key::Tab, Key::Enter]).is_empty());
    assert!(o.clean.as_ref().unwrap().confirm);
    f.pass(&mut o, 0, &[]);
    // « Non » first.
    assert!(f.keys(&mut o, 0, &[Key::Enter]).is_empty());
    assert!(!o.clean.as_ref().unwrap().confirm);
    o.clean.as_mut().unwrap().confirm = true;
    o.focus_first = true;
    f.pass(&mut o, 0, &[]);
    f.pass(&mut o, 0, &[]);
    assert_eq!(
        f.keys(&mut o, 0, &[Key::Tab, Key::Enter]),
        vec![UiAction::CleanCopies(vec!["Jeu.m3u".into()])]
    );
    o.back();
    assert_eq!(o.clean, None);
    assert_eq!(o.screen(), Some(Screen::Disks));
}

/// Design v5.0 §4: « Cassette » and « Port joystick » rows of the menu, by keyboard.
#[test]
fn eight_bit_menu_rows_by_keyboard() {
    let mut f = computer_fixture();
    f.eightbit = EightBitView {
        tape: true,
        joyport: Some(JoyportView {
            port: 2,
            forced: None,
        }),
        launch: None,
    };
    // Resume, reset, slot, save, (load disabled), Disquettes, then Lecture / Arrêt / Rembobiner, Port joystick.
    let mut o = opened(Screen::Menu, &f);
    let mut keys = [Key::Tab; 6].to_vec();
    keys.push(Key::Enter);
    assert_eq!(
        f.keys(&mut o, 0, &keys),
        vec![UiAction::Tape(TapeAction::Play)]
    );
    let mut o = opened(Screen::Menu, &f);
    let mut keys = [Key::Tab; 8].to_vec();
    keys.push(Key::Enter);
    assert_eq!(
        f.keys(&mut o, 0, &keys),
        vec![UiAction::Tape(TapeAction::Rewind)]
    );
    let mut o = opened(Screen::Menu, &f);
    let mut keys = [Key::Tab; 9].to_vec();
    keys.push(Key::Enter);
    assert_eq!(f.keys(&mut o, 0, &keys), vec![UiAction::ToggleJoyport]);
    // A port fixed by the file name cannot be switched: the row is skipped.
    f.eightbit.joyport = Some(JoyportView {
        port: 2,
        forced: Some(1),
    });
    let mut o = opened(Screen::Menu, &f);
    let mut keys = [Key::Tab; 9].to_vec();
    keys.push(Key::Enter);
    assert!(!f.keys(&mut o, 0, &keys).contains(&UiAction::ToggleJoyport));
}

/// Design v7.0 §2.4: « Manette : Numérique / DualShock » row of the menu, reached by keyboard; absent for a core
/// without pad modes.
#[test]
fn pad_mode_row_by_keyboard() {
    let reach = |f: &Fixture| {
        (0..14).any(|tabs| {
            let mut o = opened(Screen::Menu, f);
            let mut keys = vec![Key::Tab; tabs];
            keys.push(Key::Enter);
            f.keys(&mut o, 0, &keys).contains(&UiAction::TogglePadMode)
        })
    };
    let mut f = Fixture::new();
    assert!(!reach(&f));
    f.pad_dualshock = Some(false);
    assert!(reach(&f));
    f.pad_dualshock = Some(true);
    assert!(reach(&f));
}

/// « Commande de démarrage… »: typed text, Enter saves it; an invalid text cannot be saved; the menu key cancels.
#[test]
fn launch_text_is_edited_by_keyboard() {
    let mut f = Fixture::new();
    f.eightbit.launch = Some(LaunchView {
        kind: M3uLaunch::Command,
        current: None,
    });
    let mut o = opened(Screen::CoreOptions, &f);
    o.launch_edit = Some(String::new());
    o.focus_first = true;
    f.pass(&mut o, 0, &[]);
    f.pass(&mut o, 0, &[]);
    f.pass_events(&mut o, 0, vec![Event::Text("RUN\"DISC".into())]);
    let enter = [true, false]
        .map(|pressed| Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .to_vec();
    let actions = f.pass_events(&mut o, 0, enter.clone());
    assert_eq!(actions, vec![UiAction::SetLaunch("RUN\"DISC".into())]);
    assert!(o.launch_edit.is_none());

    f.eightbit.launch = Some(LaunchView {
        kind: M3uLaunch::Program,
        current: Some("intro".into()),
    });
    o.launch_edit = Some("A:B".into());
    o.focus_first = true;
    f.pass(&mut o, 0, &[]);
    f.pass(&mut o, 0, &[]);
    assert!(f.pass_events(&mut o, 0, enter).is_empty());
    o.back();
    assert!(o.launch_edit.is_none());
    assert_eq!(o.screen(), Some(Screen::CoreOptions));
}

/// « Jouer quand même »: both state rows are greyed, with the reason.
#[test]
fn states_refused_are_greyed_and_explained() {
    let mut f = Fixture::new();
    f.states_refused = true;
    f.slots[0] = SAVED;
    for n in 0..8 {
        let mut o = opened(Screen::Menu, &f);
        let mut keys = vec![Key::ArrowDown; n];
        keys.push(Key::Enter);
        let actions = f.keys(&mut o, 0, &keys);
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, UiAction::State(StateAction::Save | StateAction::Load))),
            "{actions:?}"
        );
    }
    let mut o = opened(Screen::Menu, &f);
    assert!(
        f.painted(&mut o)
            .iter()
            .any(|t| t.text == text::STATES_REFUSED.get(Lang::Fr))
    );
}

#[test]
fn key_messages_name_the_keys_and_buttons_in_the_language() {
    use winit::keyboard::KeyCode;
    let (style, up, left) = (PadStyle::Snes, JoypadButton::Up, JoypadButton::Left);
    let moved = |l| text::keys_moved(l, style, KeyCode::Space, (0, up), (1, left));
    assert_eq!(
        moved(Lang::Fr),
        "Conflit : Espace était liée à Joueur 1 Haut ; elle passe à Joueur 2 Gauche."
    );
    assert_eq!(
        moved(Lang::En),
        "Conflict: Space was assigned to Player 1 Up; it is now assigned to Player 2 Left."
    );
}
