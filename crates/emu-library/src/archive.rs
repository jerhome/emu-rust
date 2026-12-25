//! One reader for the `.zip` and `.7z` archives of games (ADR 0027): listing from the header alone, then at most one
//! entry decoded, as a stream. Nothing is ever written to the disk.
//!
//! A `.7z` is untrusted twice over: `sevenz-rust2` decodes whatever a small header declares, so every bound below is
//! checked here on the declared properties, before any decoding.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use sevenz_rust2::{Archive, Block, BlockDecoder, Coder, EncoderMethod, Password};
use zip::ZipArchive;

use crate::custom::ARCHIVE_EXTENSIONS;

/// Largest `.7z` file read. (The scan has its own bound for a `.zip`, the listing none: only its directory is read.)
pub const MAX_ARCHIVE_FILE_BYTES: u64 = 1 << 30;
/// Largest archive file of a CD, and largest CD once extracted (design v8.1 §9.3.4; copied in `emu-runtime`).
pub const MAX_DISC_ARCHIVE_BYTES: u64 = 2 << 30;
pub const MAX_DISC_BYTES: u64 = 2 << 30;
/// Entries of one archive, folders included.
pub const MAX_7Z_ENTRIES: usize = 4096;
/// Header of a `.7z` and the structures read from it, together.
pub const MAX_7Z_HEADER_KIB: usize = 24_576;
/// Time to list a `.7z`: the memory bound does not limit it (150 s measured on a header made for it).
pub const MAX_7Z_LIST_TIME: Duration = Duration::from_secs(10);
/// Dictionaries and models of one block, together: 256 MiB, plus 8 MiB for the small streams beside them.
pub const MAX_7Z_DECODER_KIB: usize = 270_336;
/// Coders of one block (BCJ2 with its three compressors takes four).
pub const MAX_7Z_CODERS: usize = 4;
/// Decoded size of the block holding an entry the scan has to decode.
pub const MAX_SCAN_DECODE: u64 = 512 * 1024 * 1024;

/// Decoded bytes between two looks at the cancellation.
const CHUNK: usize = 64 * 1024;
const GATE_POLL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntryInfo {
    /// Path as stored: untrusted (`..`, absolute, empty…), never to be joined to a folder.
    pub name: String,
    /// Declared, not checked.
    pub size: u64,
    pub crc32: Option<u32>,
    /// `false` for a folder, a link and a deletion mark.
    pub is_file: bool,
    pub access: EntryAccess,
}

/// Whether emu-rust can decode an entry, told from the header.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntryAccess {
    /// For a `.zip`, only the encryption is looked at: its method is checked when the entry is read.
    Readable,
    Encrypted,
    /// Name of the method.
    Unsupported(String),
    TooMuchMemory,
}

/// Messages in French, without any path.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ListError {
    #[error("{}", Fault::Encrypted.message())]
    Encrypted,
    /// The header itself is compressed by a method not read: its name.
    #[error("{}", Fault::Unsupported(.0.clone()).message())]
    Unsupported(String),
    #[error("{}", Fault::FileTooLarge.message())]
    TooLarge,
    #[error("{}", Fault::Corrupt.message())]
    Corrupt,
    #[error("{0}")]
    Io(#[source] io::Error),
}

/// Entries of a `.zip` or `.7z`, in archive order, from its header alone.
pub fn list_entries(path: &Path) -> Result<Vec<ArchiveEntryInfo>, ListError> {
    let format = format_of(path).ok_or(ListError::Corrupt)?;
    let never = AtomicBool::new(false);
    let reader = ArchiveReader::open(path, format, u64::MAX, &never)?;
    Ok(reader.entries.into_iter().map(|e| e.info).collect())
}

/// Distinct lower-case extensions of the files of a `.zip` or `.7z`, in archive order.
pub fn list_extensions(path: &Path) -> Result<Vec<String>, ListError> {
    let mut extensions: Vec<String> = Vec::new();
    for entry in list_entries(path)?.iter().filter(|e| e.is_file) {
        let ext = entry_file_name(entry.name.as_bytes())
            .and_then(|n| crate::scan::lower_ext(Path::new(&n)));
        if let Some(ext) = ext.filter(|e| !extensions.contains(e)) {
            extensions.push(ext);
        }
    }
    Ok(extensions)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Zip,
    SevenZ,
}

/// The one answer to "is this extension (lower case) an archive holding a game?". `.dosz` is not: it is the
/// extension of a system (DOS) that happens to be read as a zip.
pub(crate) fn is_archive_ext(ext: &str) -> bool {
    ARCHIVE_EXTENSIONS.contains(&ext)
}

pub(crate) fn format_of(path: &Path) -> Option<Format> {
    match crate::scan::lower_ext(path)?.as_str() {
        "7z" => Some(Format::SevenZ),
        "zip" | "dosz" => Some(Format::Zip),
        _ => None,
    }
}

/// Why an archive or an entry is refused.
#[derive(Debug)]
pub(crate) enum Fault {
    Io(io::Error),
    FileTooLarge,
    TooManyEntries(Option<u64>),
    HeaderTooLarge,
    /// [`MAX_7Z_LIST_TIME`] passed.
    ListTooLong,
    BlockTooLarge,
    Encrypted,
    Unsupported(String),
    TooMuchMemory,
    Corrupt,
    /// Text of the `zip` crate, shown as before 8.1.
    Zip(String),
}

impl Fault {
    /// French, for `ScanReport::errors`: never the text of `sevenz-rust2` (its `Display` is its `Debug`).
    pub(crate) fn message(&self) -> String {
        match self {
            Fault::Io(e) => e.to_string(),
            Fault::FileTooLarge => "archive trop grosse".to_owned(),
            Fault::TooManyEntries(Some(n)) => format!("archive illisible : trop d'entrées ({n})"),
            Fault::TooManyEntries(None) => "archive illisible : trop d'entrées".to_owned(),
            Fault::HeaderTooLarge => {
                "archive trop grosse : sa liste de fichiers demande trop de mémoire".to_owned()
            }
            Fault::ListTooLong => {
                "archive trop grosse : sa liste de fichiers est trop longue à lire".to_owned()
            }
            Fault::BlockTooLarge => {
                "archive trop grosse : plus de 512 Mio à décompresser pour reconnaître le jeu"
                    .to_owned()
            }
            Fault::Encrypted => {
                "archive chiffrée : emu-rust n'ouvre pas les archives à mot de passe".to_owned()
            }
            Fault::Unsupported(method) => format!("compression non prise en charge : {method}"),
            Fault::TooMuchMemory => {
                "archive trop gourmande en mémoire : plus de 256 Mio pour la décompresser"
                    .to_owned()
            }
            Fault::Corrupt => "archive abîmée".to_owned(),
            Fault::Zip(e) => format!("archive illisible : {e}"),
        }
    }
}

impl From<Fault> for ListError {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Io(e) => ListError::Io(e),
            Fault::Encrypted => ListError::Encrypted,
            Fault::FileTooLarge
            | Fault::TooManyEntries(_)
            | Fault::HeaderTooLarge
            | Fault::ListTooLong
            | Fault::BlockTooLarge
            | Fault::TooMuchMemory => ListError::TooLarge,
            Fault::Unsupported(method) => ListError::Unsupported(method),
            Fault::Corrupt | Fault::Zip(_) => ListError::Corrupt,
        }
    }
}

impl EntryAccess {
    pub(crate) fn fault(&self) -> Option<Fault> {
        match self {
            EntryAccess::Readable => None,
            EntryAccess::Encrypted => Some(Fault::Encrypted),
            EntryAccess::Unsupported(m) => Some(Fault::Unsupported(m.clone())),
            EntryAccess::TooMuchMemory => Some(Fault::TooMuchMemory),
        }
    }
}

pub(crate) struct Listed {
    pub(crate) info: ArchiveEntryInfo,
    /// Name to show and to take the extension from; `None`: the entry is skipped (see [`entry_file_name`]).
    pub(crate) file_name: Option<String>,
}

/// An open archive: the file listed is the file decoded, whatever happens to its path meanwhile.
pub(crate) struct ArchiveReader<'c> {
    pub(crate) entries: Vec<Listed>,
    cancel: &'c AtomicBool,
    inner: Inner<'c>,
}

enum Inner<'c> {
    Zip(Box<ZipArchive<BufReader<CancelRead<'c, File>>>>),
    SevenZ {
        archive: Box<Archive>,
        source: Source<'c>,
        /// Block of each entry with data.
        blocks: Vec<Option<usize>>,
    },
}

impl<'c> ArchiveReader<'c> {
    /// `max_zip`: largest `.zip` file accepted (a DOS one is not bounded, only its directory is read).
    pub(crate) fn open(
        path: &Path,
        format: Format,
        max_zip: u64,
        cancel: &'c AtomicBool,
    ) -> Result<Self, Fault> {
        Self::open_bounded(path, format, max_zip, MAX_ARCHIVE_FILE_BYTES, cancel)
    }

    /// [`Self::open`] with the bound of the `.7z` file too: an archive of a CD may be larger.
    pub(crate) fn open_bounded(
        path: &Path,
        format: Format,
        max_zip: u64,
        max_7z: u64,
        cancel: &'c AtomicBool,
    ) -> Result<Self, Fault> {
        let file = open_regular(path).map_err(Fault::Io)?;
        let size = file.metadata().map_err(Fault::Io)?.len();
        let max = match format {
            Format::Zip => max_zip,
            Format::SevenZ => max_7z,
        };
        if size > max {
            return Err(Fault::FileTooLarge);
        }
        match format {
            Format::Zip => Self::open_zip(file, size, cancel),
            // An unwinding panic of the parser condemns this archive, not the scan.
            Format::SevenZ => catch_unwind(AssertUnwindSafe(|| Self::open_7z(file, size, cancel)))
                .unwrap_or(Err(Fault::Corrupt)),
        }
    }

    fn open_zip(mut file: File, size: u64, cancel: &'c AtomicBool) -> Result<Self, Fault> {
        let max = MAX_7Z_ENTRIES as u64;
        match declared_entries(&mut file, size) {
            Ok(Some(n)) if n > max => return Err(Fault::TooManyEntries(Some(n))),
            Ok(_) => {}
            Err(e) => return Err(Fault::Io(e)),
        }
        file.seek(SeekFrom::Start(0)).map_err(Fault::Io)?;
        let archive = ZipArchive::new(BufReader::new(CancelRead {
            inner: file,
            cancel,
        }))
        .map_err(|e| Fault::Zip(e.to_string()))?;
        if archive.len() as u64 > max {
            return Err(Fault::TooManyEntries(None));
        }
        let mut entries = Vec::with_capacity(archive.len());
        for index in 0..archive.len() {
            let entry = archive
                .by_index_data(index)
                .map_err(|e| Fault::Zip(e.to_string()))?;
            let raw = entry.name_raw();
            entries.push(Listed {
                file_name: entry_file_name(raw),
                info: ArchiveEntryInfo {
                    name: String::from_utf8_lossy(raw).into_owned(),
                    size: entry.size(),
                    crc32: Some(entry.crc32()),
                    is_file: entry.is_file(),
                    access: if entry.encrypted() {
                        EntryAccess::Encrypted
                    } else {
                        EntryAccess::Readable
                    },
                },
            });
        }
        Ok(Self {
            entries,
            cancel,
            inner: Inner::Zip(Box::new(archive)),
        })
    }

    fn open_7z(file: File, size: u64, cancel: &'c AtomicBool) -> Result<Self, Fault> {
        test_point::reached(cancel);
        let mut source = Source::new(file, size, cancel);
        let password = Password::empty();
        source.deadline = Some(Instant::now() + test_point::list_time());
        let archive = Archive::read_with_memory_limit(&mut source, &password, MAX_7Z_HEADER_KIB);
        source.deadline = None;
        let archive = archive.map_err(|e| {
            // The library wraps the error of the source, or replaces it: only the source knows why it stopped.
            source.stopped.take().unwrap_or_else(|| match fault_of(e) {
                Fault::TooMuchMemory => Fault::HeaderTooLarge,
                other => other,
            })
        })?;
        if archive.files.len() > MAX_7Z_ENTRIES {
            return Err(Fault::TooManyEntries(Some(archive.files.len() as u64)));
        }
        let access: Vec<EntryAccess> = archive.blocks.iter().map(block_access).collect();
        let blocks = blocks_of_entries(&archive, &password, &mut source);
        let entries = archive
            .files
            .iter()
            .zip(&blocks)
            .map(|(file, block)| {
                let link = file.has_windows_attributes && is_link(file.windows_attributes);
                Listed {
                    file_name: entry_file_name(file.name.as_bytes()),
                    info: ArchiveEntryInfo {
                        name: file.name.clone(),
                        size: file.size,
                        crc32: u32::try_from(file.crc).ok().filter(|_| file.has_crc),
                        is_file: !file.is_directory && !file.is_anti_item && !link,
                        access: block
                            .and_then(|b| access.get(b).cloned())
                            .unwrap_or(EntryAccess::Readable),
                    },
                }
            })
            .collect();
        Ok(Self {
            entries,
            cancel,
            inner: Inner::SevenZ {
                archive: Box::new(archive),
                source,
                blocks,
            },
        })
    }

    pub(crate) fn is_7z(&self) -> bool {
        matches!(self.inner, Inner::SevenZ { .. })
    }

    /// Gives the content of entry `index` to `read`, once, as a stream. `read` may stop early; the CRC32 is only
    /// checked by the read that returns 0, so a content that matters is read to its end. In a solid `.7z` the entries
    /// before it are decoded and dropped, in the same pass; `gate` is held meanwhile (one `.7z` decoded at a time in
    /// the whole application).
    pub(crate) fn read_entry<T>(
        &mut self,
        index: usize,
        gate: Option<&Mutex<()>>,
        read: impl FnOnce(&mut dyn Read) -> io::Result<T>,
    ) -> Result<T, Fault> {
        let cancel = self.cancel;
        match &mut self.inner {
            Inner::Zip(archive) => {
                let entry = archive
                    .by_index(index)
                    .map_err(|e| Fault::Zip(e.to_string()))?;
                // One byte more than declared: a lying entry (zip bomb) is seen, and never read further.
                let declared = entry.size();
                read(&mut entry.take(declared.saturating_add(1)))
                    .map_err(|e| Fault::Zip(e.to_string()))
            }
            Inner::SevenZ {
                archive,
                source,
                blocks,
            } => {
                if let Some(fault) = self.entries.get(index).and_then(|e| e.info.access.fault()) {
                    return Err(fault);
                }
                let block = blocks.get(index).copied().flatten().ok_or(Fault::Corrupt)?;
                let _held = match gate {
                    Some(gate) => Some(wait_for(gate, cancel)?),
                    None => None,
                };
                catch_unwind(AssertUnwindSafe(|| {
                    decode_entry(archive, source, block, index, cancel, read)
                }))
                .unwrap_or(Err(Fault::Corrupt))
            }
        }
    }
}

/// `block` must exist: the library indexes with it.
fn decoder<'a, 'c>(
    block: usize,
    archive: &'a Archive,
    password: &'a Password,
    source: &'a mut Source<'c>,
) -> BlockDecoder<'a, Source<'c>> {
    BlockDecoder::new_with_memory_limit(1, MAX_7Z_DECODER_KIB, block, archive, password, source)
}

/// Block of each entry with data. The library keeps its own table private, but each block lists its entries, a slice
/// of `archive.files`, in archive order.
fn blocks_of_entries(
    archive: &Archive,
    password: &Password,
    source: &mut Source<'_>,
) -> Vec<Option<usize>> {
    let mut blocks = vec![None; archive.files.len()];
    let mut at = 0;
    for block in 0..archive.blocks.len() {
        let decoder = decoder(block, archive, password, source);
        let entries = decoder.entries();
        let Some(first) = entries.first() else {
            continue;
        };
        let Some(skipped) = archive.files[at..]
            .iter()
            .position(|f| std::ptr::eq(f, first))
        else {
            continue;
        };
        at += skipped;
        for (entry, slot) in entries.iter().zip(&mut blocks[at..]) {
            *slot = entry.has_stream.then_some(block);
        }
        at += entries.len();
    }
    blocks
}

fn decode_entry<T>(
    archive: &Archive,
    source: &mut Source<'_>,
    block: usize,
    index: usize,
    cancel: &AtomicBool,
    read: impl FnOnce(&mut dyn Read) -> io::Result<T>,
) -> Result<T, Fault> {
    let (Some(folder), Some(wanted)) = (archive.blocks.get(block), archive.files.get(index)) else {
        return Err(Fault::Corrupt);
    };
    if folder.get_unpack_size() > MAX_SCAN_DECODE {
        return Err(Fault::BlockTooLarge);
    }
    let password = Password::empty();
    let mut read = Some(read);
    let mut outcome = None;
    let mut buf = Vec::new();
    decoder(block, archive, &password, source)
        .for_each_entries(&mut |entry, stream| {
            let mut stream = DecodedRead {
                inner: stream,
                cancel,
            };
            if std::ptr::eq(entry, wanted) {
                outcome = read.take().map(|read| read(&mut stream));
                return Ok(false);
            }
            // Read to its end here: the library would drain what is left, without any cancellation.
            buf.resize(CHUNK, 0);
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => return Ok(true),
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(sevenz_rust2::Error::Io(e, "".into())),
                }
            }
        })
        .map_err(fault_of)?;
    outcome.ok_or(Fault::Corrupt)?.map_err(fault_of_io)
}

fn wait_for<'g>(gate: &'g Mutex<()>, cancel: &AtomicBool) -> Result<MutexGuard<'g, ()>, Fault> {
    loop {
        match gate.try_lock() {
            Ok(guard) => return Ok(guard),
            // It guards no data: whoever panicked while holding it left nothing half done.
            Err(TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
            Err(TryLockError::WouldBlock) => {}
        }
        if is_cancelled(cancel) {
            return Err(Fault::Io(cancelled_error()));
        }
        std::thread::sleep(GATE_POLL);
    }
}

fn fault_of(error: sevenz_rust2::Error) -> Fault {
    use sevenz_rust2::Error;
    match error {
        Error::MaxMemLimited { .. } => Fault::TooMuchMemory,
        Error::PasswordRequired | Error::MaybeBadPassword(_) => Fault::Encrypted,
        Error::UnsupportedCompressionMethod(m) if m == EncoderMethod::AES256_SHA256.name() => {
            Fault::Encrypted
        }
        // An unknown method comes as the `Debug` text of its id.
        Error::UnsupportedCompressionMethod(m) if m.starts_with('[') => {
            Fault::Unsupported("méthode inconnue".to_owned())
        }
        Error::UnsupportedCompressionMethod(m) => Fault::Unsupported(m),
        Error::Io(e, _) | Error::FileOpen(e, _) => fault_of_io(e),
        _ => Fault::Corrupt,
    }
}

/// An error of the system is reported as it is; everything else was raised while decoding.
fn fault_of_io(error: io::Error) -> Fault {
    if error.raw_os_error().is_some() {
        return Fault::Io(error);
    }
    match error.downcast::<sevenz_rust2::Error>() {
        Ok(inner) => fault_of(inner),
        Err(_) => Fault::Corrupt,
    }
}

/// Unix symbolic link (mode in the high half, announced by `0x8000`) or Windows reparse point.
fn is_link(attributes: u32) -> bool {
    let unix = attributes & 0x8000 != 0 && (attributes >> 16) & 0o170_000 == 0o120_000;
    unix || attributes & 0x400 != 0
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Compressor,
    /// Copies or transforms, without expanding.
    Filter,
}

/// The methods read, and the memory each one declares in bytes (`None`: properties too short or out of range). The
/// only list of them: a method taken out of it is refused everywhere.
fn allowed(coder: &Coder) -> Option<(Role, Option<u64>)> {
    let properties = coder.properties();
    let word = || {
        let bytes: [u8; 4] = properties.get(1..5)?.try_into().ok()?;
        Some(u64::from(u32::from_le_bytes(bytes)))
    };
    // Literal probabilities: 0x300 of 2 bytes, for each value of the lc + lp context bits.
    let literals = |bits: u8| 0x600_u64 << bits;
    let (role, memory) = match coder.encoder_method_id() {
        EncoderMethod::ID_LZMA => (
            Role::Compressor,
            properties
                .first()
                .filter(|p| **p < 9 * 5 * 5)
                .and_then(|p| Some(word()? + literals(p % 9 + p / 9 % 5))),
        ),
        EncoderMethod::ID_LZMA2 => (
            Role::Compressor,
            // The format keeps lc + lp at 4 or less.
            match properties.first() {
                Some(40) => Some(u64::from(u32::MAX)),
                Some(n) if *n < 40 => Some(((2 | u64::from(n & 1)) << (n / 2 + 11)) + literals(4)),
                _ => None,
            },
        ),
        EncoderMethod::ID_PPMD => (Role::Compressor, word()),
        EncoderMethod::ID_DEFLATE => (Role::Compressor, Some(0)),
        EncoderMethod::ID_BZIP2 => (Role::Compressor, Some(4 << 20)),
        EncoderMethod::ID_COPY
        | EncoderMethod::ID_DELTA
        | EncoderMethod::ID_BCJ2
        | EncoderMethod::ID_BCJ_X86
        | EncoderMethod::ID_BCJ_PPC
        | EncoderMethod::ID_BCJ_IA64
        | EncoderMethod::ID_BCJ_ARM
        | EncoderMethod::ID_BCJ_ARM64
        | EncoderMethod::ID_BCJ_ARM_THUMB
        | EncoderMethod::ID_BCJ_SPARC
        | EncoderMethod::ID_BCJ_RISCV => (Role::Filter, Some(0)),
        _ => return None,
    };
    Some((role, memory))
}

fn method_name(coder: &Coder) -> String {
    let id = coder.encoder_method_id();
    EncoderMethod::by_id(id).map_or_else(
        || {
            let hex: String = id.iter().map(|b| format!("{b:02X}")).collect();
            format!("méthode inconnue {hex}")
        },
        |m| m.name().to_owned(),
    )
}

/// What the declared coders of a block allow (design v8.1 §2.1). The library is laxer on every point: it counts a
/// dictionary at the size of the data, allows four times its limit per block, and chains compressors.
fn block_access(block: &Block) -> EntryAccess {
    let coders = &block.coders;
    if coders
        .iter()
        .any(|c| c.encoder_method_id() == EncoderMethod::ID_AES256_SHA256)
    {
        return EntryAccess::Encrypted;
    }
    if coders.len() > MAX_7Z_CODERS {
        return EntryAccess::Unsupported(format!("{} méthodes enchaînées", coders.len()));
    }
    let mut memory: u64 = 0;
    let mut roles = Vec::new();
    for coder in coders {
        let inputs = if coder.encoder_method_id() == EncoderMethod::ID_BCJ2 {
            4
        } else {
            1
        };
        let Some((role, declared)) = allowed(coder)
            .filter(|_| coder.num_in_streams() == inputs && coder.num_out_streams() == 1)
        else {
            return EntryAccess::Unsupported(method_name(coder));
        };
        let Some(declared) = declared else {
            return EntryAccess::Unsupported(format!("{} mal déclarée", method_name(coder)));
        };
        memory = memory.saturating_add(declared);
        roles.push(role);
    }
    if memory > MAX_7Z_DECODER_KIB as u64 * 1024 {
        return EntryAccess::TooMuchMemory;
    }
    if let Some((inner, outer)) = fed_compressor(block, &roles) {
        let name = |i: usize| coders.get(i).map(method_name).unwrap_or_default();
        return EntryAccess::Unsupported(format!("{} puis {}", name(inner), name(outer)));
    }
    EntryAccess::Readable
}

/// A compressor fed by another coder, be it a filter: the size of what it reads is bounded by nothing the entries
/// declare. Indexes of the coders, in decoding order.
fn fed_compressor(block: &Block, roles: &[Role]) -> Option<(usize, usize)> {
    // Coder reading each input stream: they are numbered across the block, in the order of `coders`. (An output has
    // the number of its coder, each has one.)
    let owner: Vec<usize> = block
        .coders
        .iter()
        .enumerate()
        .flat_map(|(i, c)| std::iter::repeat_n(i, c.num_in_streams() as usize))
        .collect();
    block.bind_pairs().find_map(|(input, output)| {
        let outer = *owner.get(usize::try_from(input).ok()?)?;
        (roles.get(outer) == Some(&Role::Compressor)).then_some((output as usize, outer))
    })
}

/// Bytes coming out of the decoder, by bounded chunks: a few packed bytes can expand to hundreds of MiB, so the
/// reads of the file are not enough to notice a cancellation.
struct DecodedRead<'a> {
    inner: &'a mut dyn Read,
    cancel: &'a AtomicBool,
}

impl Read for DecodedRead<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        test_point::reached(self.cancel);
        if is_cancelled(self.cancel) {
            return Err(cancelled_error());
        }
        let len = buf.len().min(CHUNK);
        self.inner.read(&mut buf[..len])
    }
}

/// The file of a `.7z`. Decoders may read byte by byte, and BCJ2 seeks before each read: this buffer survives a seek
/// (`BufReader` drops its own).
struct Source<'c> {
    file: File,
    cancel: &'c AtomicBool,
    len: u64,
    pos: u64,
    buf: Vec<u8>,
    buf_start: u64,
    /// While listing: the library parses the whole header in one call, which only a failed read can stop.
    deadline: Option<Instant>,
    stopped: Option<Fault>,
    reads: u32,
}

impl<'c> Source<'c> {
    fn new(file: File, len: u64, cancel: &'c AtomicBool) -> Self {
        Self {
            file,
            cancel,
            len,
            pos: 0,
            buf: Vec::new(),
            buf_start: 0,
            deadline: None,
            stopped: None,
            reads: 0,
        }
    }

    /// Looked at on every read, buffered or not: behind a slow decoder, a full buffer lasts for seconds. The clock is
    /// only read once in a while, some decoders ask for one byte at a time.
    fn check(&mut self, refill: bool) -> io::Result<()> {
        if is_cancelled(self.cancel) {
            self.stopped = Some(Fault::Io(cancelled_error()));
            return Err(cancelled_error());
        }
        self.reads = self.reads.wrapping_add(1);
        if (refill || self.reads.is_multiple_of(256))
            && self.deadline.is_some_and(|d| Instant::now() >= d)
        {
            self.stopped = Some(Fault::ListTooLong);
            return Err(io::Error::other(Fault::ListTooLong.message()));
        }
        Ok(())
    }
}

impl Read for Source<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let end = self.buf_start + self.buf.len() as u64;
        test_point::source_read(self.pos);
        let refill = !(self.buf_start..end).contains(&self.pos);
        self.check(refill)?;
        if refill {
            self.buf.clear();
            self.buf_start = self.pos;
            self.file.seek(SeekFrom::Start(self.pos))?;
            (&mut self.file)
                .take(CHUNK as u64)
                .read_to_end(&mut self.buf)?;
        }
        let from = &self.buf[(self.pos - self.buf_start) as usize..];
        let n = from.len().min(out.len());
        out[..n].copy_from_slice(&from[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Source<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        // Past the end: nothing to read there, and no overflow in `read`.
        self.pos = target
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?
            .min(self.len);
        Ok(self.pos)
    }
}

/// Where unit tests make the dependency panic, cancel between two reads or shorten the time to list. Nothing
/// outside tests.
mod test_point {
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    #[cfg(not(test))]
    pub(super) fn reached(_: &AtomicBool) {}

    #[cfg(not(test))]
    pub(super) fn source_read(_: u64) {}

    #[cfg(test)]
    pub(super) fn source_read(position: u64) {
        if PACKED.with_borrow(|packed| packed.contains(&position)) {
            PACKED_READS.set(PACKED_READS.get() + 1);
        }
    }

    #[cfg(not(test))]
    pub(super) fn list_time() -> Duration {
        super::MAX_7Z_LIST_TIME
    }

    #[cfg(test)]
    pub(super) fn list_time() -> Duration {
        LIST_TIME.get()
    }

    #[cfg(test)]
    thread_local! {
        pub(super) static COUNT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        pub(super) static CANCEL_AT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        pub(super) static PANIC_AT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// Where the packed streams are, and how many reads started there: a decoder asked for its input.
        pub(super) static PACKED: std::cell::RefCell<std::ops::Range<u64>> =
            const { std::cell::RefCell::new(0..0) };
        pub(super) static PACKED_READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
        pub(super) static LIST_TIME: std::cell::Cell<Duration> =
            const { std::cell::Cell::new(super::MAX_7Z_LIST_TIME) };
    }

    #[cfg(test)]
    pub(super) fn reached(cancel: &AtomicBool) {
        let n = COUNT.get() + 1;
        COUNT.set(n);
        if n == CANCEL_AT.get() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        assert!(n != PANIC_AT.get(), "test panic");
    }
}

fn cancelled_error() -> io::Error {
    io::Error::other("scan annulé")
}

pub(crate) fn is_cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

/// Fails every read once `cancel` is set: hashing a large file (or a zip entry) stops within one buffer.
pub(crate) struct CancelRead<'c, R> {
    pub(crate) inner: R,
    pub(crate) cancel: &'c AtomicBool,
}

impl<R: Read> Read for CancelRead<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if is_cancelled(self.cancel) {
            // Not `Interrupted`: `hash_reader` retries those.
            return Err(cancelled_error());
        }
        self.inner.read(buf)
    }
}

impl<R: Seek> Seek for CancelRead<'_, R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// Opens `path` and checks that it is still a regular file: it may have been replaced since the walk. On Unix the
/// open is non-blocking, so a FIFO swapped in does not hang the scan (no effect on regular files).
pub(crate) fn open_regular(path: &Path) -> io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("pas un fichier ordinaire"));
    }
    Ok(file)
}

/// Total entry count announced by the end-of-central-directory record (ZIP64 record if the 16-bit field is
/// saturated), read before `ZipArchive::new` allocates for it. `None` when no record is found.
fn declared_entries(file: &mut File, size: u64) -> io::Result<Option<u64>> {
    const EOCD_LEN: u64 = 22;
    const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
    const LOCATOR_LEN: u64 = 20;
    let window = size.min(EOCD_LEN + 65535);
    let start = size - window;
    file.seek(SeekFrom::Start(start))?;
    let mut tail = vec![0u8; window as usize];
    file.read_exact(&mut tail)?;
    let Some(pos) = tail
        .windows(EOCD_SIG.len())
        .rposition(|w| w == EOCD_SIG)
        .filter(|&p| p + EOCD_LEN as usize <= tail.len())
    else {
        return Ok(None);
    };
    let total = u64::from(u16::from_le_bytes([tail[pos + 10], tail[pos + 11]]));
    if total != 0xFFFF {
        return Ok(Some(total));
    }
    let eocd_at = start + pos as u64;
    if eocd_at < LOCATOR_LEN {
        return Ok(Some(total));
    }
    let mut locator = [0u8; LOCATOR_LEN as usize];
    file.seek(SeekFrom::Start(eocd_at - LOCATOR_LEN))?;
    file.read_exact(&mut locator)?;
    if locator[..4] != [0x50, 0x4b, 0x06, 0x07] {
        return Ok(Some(total));
    }
    let mut offset = [0u8; 8];
    offset.copy_from_slice(&locator[8..16]);
    let offset = u64::from_le_bytes(offset);
    let mut record = [0u8; 56];
    if offset
        .checked_add(record.len() as u64)
        .is_none_or(|end| end > size)
    {
        return Ok(Some(total));
    }
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut record)?;
    if record[..4] != [0x50, 0x4b, 0x06, 0x06] {
        return Ok(Some(total));
    }
    let mut n = [0u8; 8];
    n.copy_from_slice(&record[32..40]);
    Ok(Some(u64::from_le_bytes(n)))
}

/// Last component of an entry name (`/` or `\` separated), control characters replaced; `None` when empty,
/// `.`, `..` or too long. Only used to pick and display the entry: never joined to a path.
pub(crate) fn entry_file_name(raw: &[u8]) -> Option<String> {
    let base = raw.rsplit(|&b| b == b'/' || b == b'\\').next()?;
    let name: String = String::from_utf8_lossy(base)
        .chars()
        .map(|c| if c.is_control() { '_' } else { c })
        .collect();
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed.len() > 200 {
        return None;
    }
    Some(trimmed.to_owned())
}

#[cfg(test)]
pub(crate) mod tests;
