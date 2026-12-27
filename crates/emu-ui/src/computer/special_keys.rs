//! The keys of the added computers that no PC keyboard has, and the key of the player that types each: read from the
//! layout itself, for the help.

use std::collections::BTreeMap;

use winit::keyboard::KeyCode;

use super::keymap::KeyRemap;
use super::vkbd::KeyboardLayout;
use crate::lang::{Lang, Tr};
use crate::ui::text::key_label;

use KeyCode as K;

const SPECIAL_KEYS: [(&str, &[KeyCode]); 4] = [
    (
        "apple2",
        &[K::AltLeft, K::AltRight, K::ControlLeft, K::Delete, K::End],
    ),
    (
        "atari800",
        &[
            K::F2,
            K::F3,
            K::F4,
            K::F5,
            K::F6,
            K::Pause,
            K::Backquote,
            K::Home,
            K::Insert,
        ],
    ),
    (
        "thomson",
        &[
            K::Tab,
            K::ControlLeft,
            K::AltLeft,
            K::Backspace,
            K::Insert,
            K::Delete,
        ],
    ),
    ("zx_spectrum", &[K::ShiftLeft, K::ControlLeft]),
];

/// Below Escape: what is printed on it depends on the keyboard.
const BELOW_ESCAPE: Tr = Tr::new("touche sous Échap", "key below Esc");

/// Name of the machine, then `(key of the machine, key of the player)`.
pub(crate) type SpecialKeys = (String, Vec<(String, String)>);

/// One entry per keyboard, in the order of their names.
pub(crate) fn special_keys(l: Lang) -> Vec<SpecialKeys> {
    SPECIAL_KEYS
        .iter()
        .filter_map(|(id, codes)| {
            let layout = KeyboardLayout::load(id)?;
            let remap = KeyRemap::for_layout(&layout, &BTreeMap::new());
            let keys = codes
                .iter()
                .filter_map(|code| {
                    let retro = remap.map(*code)?;
                    let key = layout.rows.iter().flatten().find(|k| k.key == retro)?;
                    let own = match code {
                        K::Backquote => BELOW_ESCAPE.get(l).to_owned(),
                        code => key_label(l, *code),
                    };
                    Some((l.pick(&key.label).to_owned(), own))
                })
                .collect();
            Some((layout.name, keys))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_special_key_is_on_the_keyboard_of_its_machine() {
        for l in Lang::ALL {
            let all = special_keys(l);
            assert_eq!(all.len(), SPECIAL_KEYS.len());
            for ((name, keys), (_, codes)) in all.iter().zip(SPECIAL_KEYS) {
                assert_eq!(keys.len(), codes.len(), "{name}: {keys:?}");
                assert!(keys.iter().all(|(key, _)| !key.is_empty()));
            }
        }
    }
}
