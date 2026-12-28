//! Cores with two floppy drives of which the disk control serves only one ([`SecondDrive`]). They write a whole image back
//! when it leaves a drive: the same disk in both would lose what was saved on it.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Disks, MAX_MEDIA_IMAGES, copy_name, is_playlist};
use crate::error::RuntimeError;

/// The core has two drives and puts the first two images of a playlist in them at launch. Its disk control changes the
/// disk of the second one, although it reports image 0 as the current one; it cannot remove an image (px68k, d61c37b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondDrive {
    /// Core option that says which drive the disk control serves.
    pub option: String,
    /// Its value for the first drive; the second one with any other.
    pub first: String,
}

/// What a [`SecondDrive`] core holds, which it does not tell.
#[derive(Debug, Clone, Default)]
pub(crate) struct Drives {
    /// Not known before the first look at the list of the core.
    loaded: Option<[Option<PathBuf>; 2]>,
    /// Copies deleted during the session: still in the list of the core.
    deleted: Vec<PathBuf>,
}

/// The drives as they are now.
pub(super) struct Loaded {
    /// The one of the disk control, 0 or 1.
    active: usize,
    disks: [Option<PathBuf>; 2],
}

impl Loaded {
    pub fn active(&self) -> Option<&Path> {
        self.disks[self.active].as_deref()
    }

    pub fn other(&self) -> Option<&Path> {
        self.disks[1 - self.active].as_deref()
    }
}

impl Disks<'_> {
    /// `None` for a core with a single drive.
    pub(super) fn drives(&mut self) -> Option<Loaded> {
        let rule = self.emulator.media_rules.as_ref()?.second_drive.clone()?;
        let prepared = self.emulator.prepared.as_ref()?;
        let content = prepared.content.clone();
        let disks = match prepared.drives.loaded.clone() {
            Some(disks) => disks,
            None => {
                let disks = if is_playlist(&content) {
                    [self.image_path(0), self.image_path(1)]
                } else {
                    // Alone, the disk is not in the list of the core.
                    [self.image_path(0).or(Some(content)), None]
                };
                self.emulator.prepared.as_mut()?.drives.loaded = Some(disks.clone());
                disks
            }
        };
        let options = self.emulator.core.options();
        let first = options
            .iter()
            .any(|o| o.key == rule.option && o.current == rule.first);
        Some(Loaded {
            active: usize::from(!first),
            disks,
        })
    }

    pub(crate) fn has_two_drives(&mut self) -> bool {
        self.drives().is_some()
    }

    fn note_drive(&mut self, drive: usize, disk: Option<PathBuf>) {
        if let Some(prepared) = self.emulator.prepared.as_mut()
            && let Some(loaded) = &mut prepared.drives.loaded
        {
            loaded[drive] = disk;
        }
    }

    fn image_path(&mut self, index: u32) -> Option<PathBuf> {
        self.control().ok()?.image_path(index)
    }

    pub(super) fn index_of_path(&mut self, path: &Path) -> Option<u32> {
        let num = self.control().ok()?.num_images();
        let num = num.min(MAX_MEDIA_IMAGES as u32);
        (0..num).find(|&i| self.image_path(i).as_deref() == Some(path))
    }

    /// The disk in the drive that the menu does not change: [`Self::insert`] refuses it. `None` for a core with a single
    /// drive, or when that drive is empty.
    pub fn other_drive(&mut self) -> Option<u32> {
        let other = self.drives()?.other()?.to_path_buf();
        self.index_of_path(&other)
    }

    /// One of the two drives holds `copy`.
    pub(crate) fn holds(&mut self, copy: &Path) -> bool {
        // The core may spell the path otherwise.
        let real = fs::canonicalize(copy).ok();
        let is_copy =
            |disk: &Path| disk == copy || real.is_some() && fs::canonicalize(disk).ok() == real;
        self.drives()
            .is_some_and(|d| d.active().is_some_and(is_copy) || d.other().is_some_and(is_copy))
    }

    /// The core cannot take an image out of its list: a deleted one is left out of ours.
    pub(crate) fn note_deleted(&mut self, copy: &Path) {
        if let Some(prepared) = self.emulator.prepared.as_mut() {
            prepared.drives.deleted.push(copy.to_path_buf());
        }
    }

    pub(super) fn is_deleted(&self, path: &Path) -> bool {
        let prepared = self.emulator.prepared.as_ref();
        prepared.is_some_and(|p| p.drives.deleted.iter().any(|d| d == path))
    }

    pub(super) fn note_back(&mut self, path: &Path) {
        if let Some(prepared) = self.emulator.prepared.as_mut() {
            prepared.drives.deleted.retain(|d| d != path);
        }
    }

    pub(super) fn insert_in_drive(
        &mut self,
        index: u32,
        drives: &Loaded,
    ) -> Result<(), RuntimeError> {
        let path = self
            .image_path(index)
            .filter(|path| !self.is_deleted(path))
            .ok_or_else(|| {
                RuntimeError::InvalidMediaSet(format!("disk {} is not there any more", index + 1))
            })?;
        if drives.other() == Some(&path) {
            return Err(RuntimeError::InvalidMediaSet(format!(
                "{} is already in the other drive",
                copy_name(&path)
            )));
        }
        let previous = drives
            .active()
            .and_then(|p| Some((p.to_path_buf(), self.index_of_path(p)?)));
        self.control()?.set_ejected(true)?;
        self.note_drive(drives.active, None);
        let put = |disks: &mut Self, index: u32, path: PathBuf| {
            let mut control = disks.control()?;
            control.set_image_index(index)?;
            control.set_ejected(false)?;
            disks.note_drive(drives.active, Some(path));
            Ok(())
        };
        let inserted = put(self, index, path);
        if inserted.is_err()
            && let Some((path, index)) = previous
        {
            let back: Result<(), RuntimeError> = put(self, index, path);
            if let Err(e) = back {
                tracing::warn!("previous disk not reinserted: {}", e.without_path());
            }
        }
        inserted
    }

    /// The next disk that is in neither drive (wraps); the one in the drive stays when there is none.
    pub(super) fn next_in_drive(&mut self, drives: &Loaded) -> Result<u32, RuntimeError> {
        let num = self.control()?.num_images().min(MAX_MEDIA_IMAGES as u32);
        let current = self.current();
        let start = current.map_or(0, |c| c + 1);
        for index in (0..num).map(|i| (start + i) % num) {
            if Some(index) == current {
                continue;
            }
            let free = self
                .image_path(index)
                .is_some_and(|p| drives.other() != Some(&p) && !self.is_deleted(&p));
            if free {
                self.insert_in_drive(index, drives)?;
                return Ok(index);
            }
        }
        current.ok_or_else(|| RuntimeError::InvalidMediaSet("no other disk image".into()))
    }

    pub(super) fn eject_drive(&mut self, drives: &Loaded) -> Result<(), RuntimeError> {
        let mut control = self.control()?;
        control.set_ejected(true)?;
        if control.is_ejected() {
            self.note_drive(drives.active, None);
        }
        Ok(())
    }
}
