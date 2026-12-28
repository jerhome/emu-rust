//! What a core never gets: the buttons, keys and option values that open a menu or a keyboard of its own, or cut the
//! mouse of the player (design v8.6, keyboard and mouse, §8.2).

use std::collections::BTreeMap;

use emu_runtime::{CoreOption, Emulator, InputBackend, InputFrame, JoypadButton, RetroKey};

/// Values of the options whose key starts with `options`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Values {
    options: &'static str,
    withheld: &'static [&'static str],
    /// What the core gets in their place.
    instead: &'static str,
    /// The options that have a withheld value as their default.
    by_default: &'static [&'static str],
}

/// What one core never gets, from any device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Withheld {
    buttons: &'static [JoypadButton],
    keys: Vec<RetroKey>,
    values: Option<Values>,
}

/// The pad of px68k types keys. Two of them are its menu, which puts the disks of the player themselves in its drives,
/// and its keyboard, which leaves the pad dead.
const PX68K_PAD: Values = Values {
    options: "px68k_j2k_",
    withheld: &["menu", "osd_keyboard"],
    instead: "none",
    by_default: &["px68k_j2k_p1_l2", "px68k_j2k_p1_r2", "px68k_j2k_p2_l2"],
};

impl Withheld {
    pub fn of(core_id: &str) -> Self {
        let (buttons, keys): (&'static [JoypadButton], &[&str]) = match core_id {
            // Select cuts the mouse, L opens the keyboard of the core, F10 its menu, which lists the folders of the player.
            "minivmac" => (&[JoypadButton::Select, JoypadButton::L], &["f10"]),
            // Its menu, see [`PX68K_PAD`].
            "px68k" => (&[], &["f12"]),
            _ => (&[], &[]),
        };
        let values = match core_id {
            "px68k" => Some(PX68K_PAD),
            #[cfg(test)]
            tests::MOCK => Some(tests::MOCK_VALUES),
            _ => None,
        };
        Self {
            buttons,
            keys: keys.iter().filter_map(|k| RetroKey::from_name(k)).collect(),
            values,
        }
    }

    /// The options of a launch, the withheld values replaced.
    pub fn at_launch(&self, options: Vec<(String, String)>) -> Vec<(String, String)> {
        let Some(values) = &self.values else {
            return options;
        };
        let mut all: BTreeMap<String, String> = values
            .by_default
            .iter()
            .map(|key| ((*key).to_owned(), values.instead.to_owned()))
            .collect();
        all.extend(options.into_iter().map(|(key, value)| {
            let value = self.allowed(&key, &value).to_owned();
            (key, value)
        }));
        all.into_iter().collect()
    }

    /// Replaces the withheld values that a core has on its own once loaded, before its first image.
    pub fn apply(&self, emulator: &mut Emulator) {
        if self.values.is_none() {
            return;
        }
        for option in emulator.options() {
            let value = self.allowed(&option.key, &option.current);
            if value != option.current
                && let Err(e) = emulator.set_option(&option.key, value)
            {
                tracing::warn!("{} is still {}: {e}", option.key, option.current);
            }
        }
    }

    /// `value`, or what the core gets in its place.
    pub fn allowed<'a>(&self, key: &str, value: &'a str) -> &'a str {
        match &self.values {
            Some(v) if key.starts_with(v.options) && v.withheld.contains(&value) => v.instead,
            _ => value,
        }
    }

    /// The options as the player sees them.
    pub fn shown(&self, mut options: Vec<CoreOption>) -> Vec<CoreOption> {
        for option in &mut options {
            let CoreOption {
                key,
                values,
                default,
                current,
                ..
            } = option;
            values.retain(|v| self.allowed(key, &v.value) == v.value);
            for value in [default, current] {
                *value = self.allowed(key, value).to_owned();
            }
        }
        options
    }
}

/// `inner` without what is withheld.
pub(crate) struct WithheldInputs<'a> {
    pub inner: &'a mut dyn InputBackend,
    pub withheld: &'a Withheld,
}

impl InputBackend for WithheldInputs<'_> {
    fn poll(&mut self, frame_index: u64, state: &mut InputFrame) {
        self.inner.poll(frame_index, state);
        for button in self.withheld.buttons {
            for pad in &mut state.pads {
                pad.set(*button, false);
            }
        }
        for key in &self.withheld.keys {
            state.keyboard.set(*key, false);
        }
        state
            .key_events
            .retain(|e| !self.withheld.keys.contains(&e.key));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use emu_runtime::KeyEvent;

    use super::*;
    use crate::computer::vkbd::KeyboardLayout;

    /// The mock core under this name.
    pub(crate) const MOCK: &str = "mock_withheld";
    pub(super) const MOCK_VALUES: Values = Values {
        options: "mock_col",
        withheld: &["red", "blue"],
        instead: "green",
        by_default: &[],
    };

    /// Every button and every key, held and pressed.
    struct Everything;

    impl InputBackend for Everything {
        fn poll(&mut self, _frame_index: u64, state: &mut InputFrame) {
            for button in JoypadButton::ALL {
                for pad in &mut state.pads {
                    pad.set(button, true);
                }
            }
            for key in (1..RetroKey::LAST).filter_map(RetroKey::new) {
                state.keyboard.set(key, true);
                state.key_events.push(KeyEvent {
                    key,
                    down: true,
                    character: 0,
                    modifiers: emu_runtime::KeyModifiers::default(),
                });
            }
        }
    }

    /// The buttons, then the keys, that do not reach the core.
    fn missing(core: &str) -> (Vec<JoypadButton>, Vec<RetroKey>) {
        let mut frame = InputFrame::default();
        let withheld = Withheld::of(core);
        WithheldInputs {
            inner: &mut Everything,
            withheld: &withheld,
        }
        .poll(0, &mut frame);
        let buttons = JoypadButton::ALL.into_iter();
        let buttons = buttons.filter(|b| frame.pads.iter().all(|p| !p.is_pressed(*b)));
        let keys: Vec<RetroKey> = (1..RetroKey::LAST)
            .filter_map(RetroKey::new)
            .filter(|k| !frame.keyboard.is_pressed(*k))
            .collect();
        for key in &keys {
            assert!(frame.key_events.iter().all(|e| e.key != *key));
        }
        let events = usize::from(RetroKey::LAST) - 1 - keys.len();
        assert_eq!(frame.key_events.len(), events);
        (buttons.collect(), keys)
    }

    #[test]
    fn a_core_never_gets_what_opens_its_own_menu() {
        let key = |name| RetroKey::from_name(name).unwrap();
        assert_eq!(
            missing("minivmac"),
            (
                vec![JoypadButton::Select, JoypadButton::L],
                vec![key("f10")]
            )
        );
        assert_eq!(missing("px68k"), (vec![], vec![key("f12")]));
        assert_eq!(missing("hatari"), (vec![], vec![]));
    }

    #[test]
    fn the_virtual_keyboard_shows_no_key_that_goes_nowhere() {
        for (core, layout) in [("minivmac", "macintosh"), ("px68k", "x68000")] {
            let layout = KeyboardLayout::load(layout).expect(core);
            for key in layout.rows.iter().flatten() {
                assert!(
                    !Withheld::of(core).keys.contains(&key.key),
                    "{core}: {key:?}"
                );
            }
        }
    }
}
