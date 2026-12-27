//! The only way from the interface to `[[added_machines]]` of `cores.toml` (design v8.6, keyboard and mouse, §3.3).
#![allow(dead_code)] // Lot 0 of #37: the UI lot calls these three and removes this line.

use std::path::Path;

use emu_assets::cores::{AddedMachine, CoreId, CorePreferences};
use emu_library::SystemInfo;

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
    use super::*;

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
