//! Arcade games (design v8.5): the cores whose list emu-rust reads, and these lists.

pub(crate) mod check;
pub(crate) mod files;
mod list;

pub use list::ArcadeList;

/// A core whose list of games is published by libretro-database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArcadeSource {
    pub core: &'static str,
    /// Folder of libretro-database.
    pub repo_dir: &'static str,
    /// Name of the file in that folder, extension included.
    pub file: &'static str,
    /// Folder of libretro-thumbnails.
    pub thumbnails: &'static str,
    pub reads_7z: bool,
    /// Folders of `system/` where the core also looks for archives; "" is `system/` itself.
    pub(crate) system_folders: &'static [&'static str],
    /// The list tells the revisions of a BIOS, only one of which is needed, from its other files.
    pub(crate) marks_bios_revisions: bool,
    /// The core knows a game only by the exact name of its archive, capitals included, on every system.
    pub(crate) exact_name: bool,
}

impl ArcadeSource {
    /// Name under which the list is kept in the folder of the lists.
    pub fn list_file(&self) -> String {
        format!("{}.xml", self.core)
    }
}

/// In the order that decides the title of a game and the first core of the machine.
pub const ARCADE_SOURCES: &[ArcadeSource] = &[
    ArcadeSource {
        core: "fbneo",
        repo_dir: "metadat/fbneo-split/",
        file: "FinalBurn Neo (ClrMame Pro XML, Arcade only).dat",
        thumbnails: "FBNeo - Arcade Games",
        reads_7z: true,
        system_folders: &["fbneo", ""],
        marks_bios_revisions: false,
        exact_name: true,
    },
    ArcadeSource {
        core: "mame2003_plus",
        repo_dir: "metadat/mame/",
        file: "MAME 2003-Plus XML.xml",
        thumbnails: "MAME",
        reads_7z: false,
        system_folders: &[],
        marks_bios_revisions: true,
        exact_name: false,
    },
];

/// What the check of an archive against the list of a core says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArcadeStatus {
    Unchecked,
    Complete,
    BiosMissing,
    ParentMissing,
    OtherVersion,
    HardDisk,
    /// Every file is there, but the core only opens the archive under another case of its name: the one in `missing`.
    BadName,
    Unknown,
}

const STATUS_KEYS: &[(ArcadeStatus, &str)] = &[
    (ArcadeStatus::Unchecked, "unchecked"),
    (ArcadeStatus::Complete, "complete"),
    (ArcadeStatus::BiosMissing, "bios_missing"),
    (ArcadeStatus::ParentMissing, "parent_missing"),
    (ArcadeStatus::OtherVersion, "other_version"),
    (ArcadeStatus::HardDisk, "hard_disk"),
    (ArcadeStatus::BadName, "bad_name"),
    (ArcadeStatus::Unknown, "unknown"),
];

impl ArcadeStatus {
    /// Stored in `arcade_check.status`.
    pub(crate) fn key(self) -> &'static str {
        STATUS_KEYS
            .iter()
            .find(|(s, _)| *s == self)
            .map_or("unchecked", |(_, key)| key)
    }

    /// A status written by a newer version reads as `Unchecked`.
    pub(crate) fn from_key(key: &str) -> Self {
        STATUS_KEYS
            .iter()
            .find(|(_, k)| *k == key)
            .map_or(ArcadeStatus::Unchecked, |(s, _)| *s)
    }
}

/// What one core says of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArcadeCheck {
    pub core: String,
    pub title: Option<String>,
    pub status: ArcadeStatus,
    /// `neogeo.zip`, `puckman.zip`, the files of another version, or the right name of the archive (`BadName`).
    pub missing: Vec<String>,
    /// The list says that the emulation is not good.
    pub poor: bool,
    /// Archive of separate sounds, without extension.
    pub samples: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArcadeGame {
    /// Core the user keeps for this game; `None`: automatic.
    pub kept_core: Option<String>,
    /// In the order of [`ARCADE_SOURCES`].
    pub checks: Vec<ArcadeCheck>,
}

pub fn arcade_source(core: &str) -> Option<&'static ArcadeSource> {
    ARCADE_SOURCES.iter().find(|s| s.core == core)
}
