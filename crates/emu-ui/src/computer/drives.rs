//! Cores with two floppy drives of which the « Disquettes » menu changes only one.

use emu_runtime::SecondDrive;

/// `None`: one drive. A core with two puts the first two disks of a game in them itself.
pub(crate) fn second_drive(core_id: &str) -> Option<SecondDrive> {
    let (option, first) = match core_id {
        "px68k" => ("px68k_disk_drive", "FDD0"),
        #[cfg(test)]
        super::withheld::tests::MOCK => ("mock_speed", "3"),
        _ => return None,
    };
    Some(SecondDrive {
        option: option.to_owned(),
        first: first.to_owned(),
    })
}
