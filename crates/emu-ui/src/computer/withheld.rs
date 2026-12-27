//! Buttons and keys that a core never gets: they open a menu or a keyboard of its own, or cut the mouse of the player
//! (design v8.6, keyboard and mouse, §8.2).

use emu_runtime::{InputBackend, InputFrame, JoypadButton, RetroKey};

/// What one core never gets, from any device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Withheld {
    buttons: &'static [JoypadButton],
    keys: Vec<RetroKey>,
}

impl Withheld {
    pub fn of(core_id: &str) -> Self {
        let (buttons, keys): (&'static [JoypadButton], &[&str]) = match core_id {
            // Select cuts the mouse, L opens the keyboard of the core, F10 its menu, which lists the folders of the player.
            "minivmac" => (&[JoypadButton::Select, JoypadButton::L], &["f10"]),
            // Both open the menu of the core, which puts the disks of the player themselves in its drives.
            "px68k" => (&[JoypadButton::L2], &["f12"]),
            _ => (&[], &[]),
        };
        Self {
            buttons,
            keys: keys.iter().filter_map(|k| RetroKey::from_name(k)).collect(),
        }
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
mod tests {
    use emu_runtime::KeyEvent;

    use super::*;
    use crate::computer::vkbd::KeyboardLayout;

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
        assert_eq!(missing("px68k"), (vec![JoypadButton::L2], vec![key("f12")]));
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
