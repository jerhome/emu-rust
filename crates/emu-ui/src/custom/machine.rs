//! The only way from the interface to `[[added_machines]]` of `cores.toml` (design v8.6, keyboard and mouse, §3.3).

use std::collections::BTreeSet;
use std::path::Path;

use emu_assets::cores::{AddedInput, AddedMachine, CoreId, CoreInfo, CorePreferences, Pretested};
use emu_library::{InputDefault, SystemInfo};

use super::Support;
use super::draft::{AddRow, Machine};

/// The entry of the game being launched; `None` for an official system.
pub(crate) fn machine_of<'a>(
    prefs: &'a CorePreferences,
    core: &CoreId,
    system: Option<&SystemInfo>,
) -> Option<&'a AddedMachine> {
    let system = system.filter(|s| s.is_custom())?;
    prefs.added_machine(core, system.libretro_name())
}

/// `options`, then `copy_options` when `on_copy`.
pub(crate) fn machine_options(machine: &AddedMachine, on_copy: bool) -> Vec<(String, String)> {
    let copy = on_copy.then_some(&machine.copy_options);
    machine
        .options
        .iter()
        .chain(copy.into_iter().flatten())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// The machines `info` has: those that `cores.toml` offers for the core, else those of the `.info`.
pub(super) fn databases<'a>(info: &'a CoreInfo, prefs: &'a CorePreferences) -> Vec<&'a str> {
    let offered = prefs.offered_machines(&info.id);
    if offered.is_empty() {
        info.databases.iter().map(String::as_str).collect()
    } else {
        offered
    }
}

/// The machines without CDs that the player added for `core`: a file alone does not tell which one plays it.
pub(crate) fn machines_added_for(core: &CoreId) -> Vec<&'static SystemInfo> {
    emu_library::catalog()
        .customs()
        .filter(|c| c.cores.iter().any(|id| id == core.as_str()))
        .filter_map(|c| emu_library::system(&c.id))
        .filter(|s| !s.disc)
        .collect()
}

/// The options whose default is not the same for every machine of `core`, or for a copy and a file in its place: a
/// choice of the player for all of them is kept whatever its value.
pub(crate) fn shared_options(prefs: &CorePreferences, core: &CoreId) -> BTreeSet<String> {
    emu_library::catalog()
        .customs()
        .filter_map(|c| emu_library::system(&c.id))
        .filter_map(|s| machine_of(prefs, core, Some(s)))
        .flat_map(|m| m.options.keys().chain(m.copy_options.keys()))
        .cloned()
        .collect()
}

/// `(port, device)` of a launch, in the order they are set: `pad` (the pad mode), then those of the machine. A device
/// that the core refuses leaves the one before.
pub(crate) fn machine_ports(
    mut pad: Vec<(u32, u32)>,
    machine: Option<&AddedMachine>,
) -> Vec<(u32, u32)> {
    let ports = machine.map_or(&[][..], |m| m.ports.as_slice());
    pad.extend(ports.iter().map(|p| (p.port, p.device)));
    pad
}

/// The start mode of a game of `system`, without any choice of the player.
pub(crate) fn machine_input(
    machine: Option<&AddedMachine>,
    system: Option<&SystemInfo>,
) -> InputDefault {
    match machine.and_then(|m| m.input) {
        Some(AddedInput::Joystick) => InputDefault::Joystick,
        Some(AddedInput::Keyboard) => InputDefault::Keyboard,
        None => system.map_or(InputDefault::Keyboard, |s| s.default_input),
    }
}

/// How emu-rust tried `machine` with `core` before its release.
pub(crate) fn pretested(
    prefs: &CorePreferences,
    core: &CoreId,
    machine: &Machine,
) -> Option<Pretested> {
    let arcade = machine.support == Support::Arcade;
    let database = machine.database.as_deref().filter(|_| !arcade);
    prefs.added_machine(core, database)?.pretested
}

/// The one label of a core in the list, and the machines it is about; none named: all of them. A machine tried by hand
/// hides those that were tried automatically.
pub(crate) fn row_pretested<'a>(
    prefs: &CorePreferences,
    row: &'a AddRow,
) -> Option<(Pretested, Vec<&'a str>)> {
    let of = |label| -> Vec<&'a str> {
        let machines = row.machines.iter();
        machines
            .filter(|m| pretested(prefs, &row.core, m) == Some(label))
            .map(|m| m.name.as_str())
            .collect()
    };
    let (label, names) = [Pretested::Manual, Pretested::Automatic]
        .into_iter()
        .map(|label| (label, of(label)))
        .find(|(_, names)| !names.is_empty())?;
    let every = names.len() == row.machines.len();
    Some((label, if every { Vec::new() } else { names }))
}

/// The required files of the core that are not in `system_dir`, whatever the system. Empty: the launch goes on.
pub(crate) fn missing_required(
    prefs: &CorePreferences,
    core: &CoreId,
    system_dir: &Path,
) -> Vec<String> {
    prefs
        .required_files(core)
        .into_iter()
        .filter(|file| !system_dir.join(file).is_file())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use emu_assets::cores::PortDevice;

    use super::*;
    use crate::computer::vkbd::KeyboardLayout;

    #[test]
    fn copy_options_need_a_working_copy() {
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        let machine = AddedMachine {
            options: [pair("autorun", "enabled")].into(),
            copy_options: [pair("protect", "disabled")].into(),
            ..AddedMachine::default()
        };
        assert_eq!(
            machine_options(&machine, false),
            [pair("autorun", "enabled")]
        );
        assert_eq!(
            machine_options(&machine, true),
            [pair("autorun", "enabled"), pair("protect", "disabled")]
        );
    }

    #[test]
    fn the_ports_of_the_machine_come_after_the_pad_mode() {
        let port = |port, device| PortDevice { port, device };
        let machine = AddedMachine {
            ports: vec![port(2, 513), port(0, 3)],
            ..AddedMachine::default()
        };
        let ports = |pad, machine| machine_ports(pad, machine);
        let pad = vec![(0, 261), (1, 261)];
        let expected = [(0, 261), (1, 261), (2, 513), (0, 3)];
        assert_eq!(ports(pad.clone(), Some(&machine)), expected);
        assert_eq!(ports(pad.clone(), None), pad);
        assert!(ports(Vec::new(), None).is_empty());
    }

    /// The machines of the contract (design v8.6, keyboard and mouse, §4) that may name a keyboard.
    #[test]
    fn every_keyboard_of_the_data_is_one_of_emu_rust() {
        let prefs = CorePreferences::builtin();
        for (core, database, keyboard) in [
            ("fuse", "Sinclair - ZX Spectrum", "zx_spectrum"),
            ("fuse", "Sinclair - ZX Spectrum +3", "zx_spectrum"),
            ("atari800", "Atari - 8-bit Family", "atari800"),
            ("theodore", "Thomson - MOTO", "thomson"),
            ("applewin", "Apple - II", "apple2"),
            ("vice_xvic", "Commodore - VIC-20", "c64"),
            ("vice_x128", "Commodore - 128", "c64"),
            ("px68k", "Sharp - X68000", "x68000"),
            ("minivmac", "Apple - Macintosh", "macintosh"),
        ] {
            let core_id = CoreId::new(core).unwrap();
            let machine = prefs.added_machine(&core_id, Some(database));
            let machine = machine.unwrap_or_else(|| panic!("{core}: {database}"));
            assert_eq!(machine.keyboard.as_deref(), Some(keyboard), "{core}");
            assert!(KeyboardLayout::load(keyboard).is_some(), "{keyboard}");
        }
    }

    /// Without its files, px68k crashes; minivmac shows a black screen, and the player may go on.
    #[test]
    fn only_the_x68000_is_refused_without_its_files() {
        let prefs = CorePreferences::builtin();
        let dir = tempfile::tempdir().unwrap();
        let missing = |core| missing_required(&prefs, &CoreId::new(core).unwrap(), dir.path());
        assert_eq!(missing("px68k"), ["keropi/iplrom.dat", "keropi/cgrom.dat"]);
        assert!(missing("minivmac").is_empty());
    }

    #[test]
    fn a_required_file_is_missed_until_it_is_there() {
        let core = CoreId::new("px68k").unwrap();
        let machine = AddedMachine {
            core: "px68k".into(),
            required_files: vec!["keropi/iplrom.dat".into()],
            ..AddedMachine::default()
        };
        let prefs = CorePreferences::builtin().with_added_machines(vec![machine]);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            missing_required(&prefs, &core, dir.path()),
            ["keropi/iplrom.dat"]
        );
        std::fs::create_dir(dir.path().join("keropi")).unwrap();
        std::fs::write(dir.path().join("keropi/iplrom.dat"), b"x").unwrap();
        assert!(missing_required(&prefs, &core, dir.path()).is_empty());
        let other = CoreId::new("minivmac").unwrap();
        assert!(missing_required(&prefs, &other, dir.path()).is_empty());
    }
}
