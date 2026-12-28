//! The keys of the added computers that no PC keyboard has, and the key of the player that types each: read from the
//! layout itself, for the help.

use std::collections::BTreeMap;

use winit::keyboard::KeyCode;

use super::keymap::KeyRemap;
use super::vkbd::KeyboardLayout;
use crate::lang::{Lang, Tr};
use crate::ui::text::key_label;

use KeyCode as K;

const SPECIAL_KEYS: [(&str, &[KeyCode]); 6] = [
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
    ("macintosh", &[K::AltLeft, K::ControlLeft]),
    (
        "x68000",
        &[
            K::AltLeft,
            K::AltRight,
            K::F11,
            K::Pause,
            K::End,
            K::PageDown,
            K::PageUp,
            K::PrintScreen,
            K::ScrollLock,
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

/// What else the player of a machine has to know of its disks.
pub(crate) const DISK_NOTES: [Tr; 2] = [
    Tr::new(
        "Macintosh : pour un jeu en plusieurs disquettes ou une liste (.m3u), emu-rust demande quelle \
         disquette lancer. On n'en change pas pendant la partie. La touche Option n'existe pas dans ce core.",
        "Macintosh: for a game on several disks or a list (.m3u), emu-rust asks which disk to start. It \
         cannot be changed during the game. This core has no Option key.",
    ),
    Tr::new(
        "Sharp X68000 : les deux premières disquettes d'un jeu sont déjà dans les deux lecteurs. Le menu \
         « Disquettes » change celle du second lecteur. Pour changer celle du premier, réglez d'abord l'option \
         « Swap Disks on Drive » du core sur FDD0. Si un jeu a plus de dix disquettes, le core ne voit que les dix \
         premières.",
        "Sharp X68000: the first two disks of a game are already in the two drives. The \"Floppy disks\" menu \
         changes the one in the second drive. To change the one in the first drive, first set the core option \
         \"Swap Disks on Drive\" to FDD0. If a game has more than ten disks, the core sees only the first ten.",
    ),
];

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
