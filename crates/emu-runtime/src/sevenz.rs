//! Reads entries of a `.7z` (ADR 0027), as `emu_library::archive` does for the scan: the rules on coders, memory and
//! time are the same (the crate graph forbids sharing them), the bounds on sizes are those of a launch.
//!
//! The archive is untrusted: `sevenz-rust2` decodes whatever a small header declares, so every bound is checked on the
//! declared properties before any decoding, then again on the bytes that come out.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use sevenz_rust2::{Archive, Block, BlockDecoder, Coder, EncoderMethod, Password};

use crate::archive::{
    ArchiveError, MAX_7Z_CODERS, MAX_7Z_DECODER_KIB, MAX_7Z_ENTRIES, MAX_7Z_HEADER_KIB,
    MAX_ARCHIVE_FILE_BYTES,
};
use crate::content::{ArchiveEntry, entry_file_name};
use crate::crash;
use crate::emulator::MAX_CONTENT_SIZE;
use crate::media::MAX_COPY_BYTES;

/// Decoded bytes between two looks at the cancellation.
const CHUNK: usize = 64 * 1024;
/// 1970-01-01 in the dates of a `.7z`, counted by 100 ns since 1601.
const UNIX_EPOCH_NT: u64 = 116_444_736_000_000_000;

/// An open archive: the file listed is the file decoded, whatever happens to its path meanwhile. To be dropped after
/// any error.
pub(crate) struct SevenZ<'c> {
    archive: Archive,
    source: Source<'c>,
    /// Block of each entry with data.
    blocks: Vec<Option<usize>>,
    bounds: Bounds,
    cancel: &'c AtomicBool,
}

/// Writes one entry to the output it is given: see [`SevenZ::extract_each`].
pub(crate) type Fill<'a> = dyn FnMut(&mut dyn Write) -> Result<(), ArchiveError> + 'a;

/// Bounds on what the archive declares.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bounds {
    /// The archive file.
    pub archive: u64,
    pub entries: usize,
    /// Decoded size of one entry.
    pub entry: u64,
    /// Decoded size of one block, up to its last wanted entry.
    pub block: u64,
}

impl Bounds {
    /// Cartridges and floppies.
    const LAUNCH: Self = Self {
        archive: MAX_ARCHIVE_FILE_BYTES,
        entries: MAX_7Z_ENTRIES,
        entry: MAX_CONTENT_SIZE,
        block: MAX_COPY_BYTES,
    };
}

/// One line of the list of files, as the archive gives it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Listed<'a> {
    /// For [`ArchiveEntry::index`].
    pub index: usize,
    /// With its folders. Untrusted.
    pub path: &'a str,
    pub kind: ListedKind,
    pub size: u64,
    pub crc32: Option<u32>,
    /// Nanoseconds since the Unix epoch.
    pub mtime: Option<u128>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListedKind {
    File,
    Folder,
    /// Unix symbolic link or Windows reparse point.
    Link,
    /// Deletion mark of an update archive.
    Deletion,
}

impl<'c> SevenZ<'c> {
    /// Reads the list of files, nothing else.
    pub fn open(path: &Path, cancel: &'c AtomicBool) -> Result<Self, ArchiveError> {
        Self::open_within(path, cancel, Bounds::LAUNCH)
    }

    pub fn open_within(
        path: &Path,
        cancel: &'c AtomicBool,
        bounds: Bounds,
    ) -> Result<Self, ArchiveError> {
        let file = open_regular(path).map_err(read_error)?;
        let size = file.metadata().map_err(read_error)?.len();
        if size > bounds.archive {
            return Err(ArchiveError::FileTooLarge);
        }
        // An unwinding panic of the parser condemns the archive, not the application.
        let opened = catch_unwind(AssertUnwindSafe(|| Self::list(file, size, cancel, bounds)))
            .unwrap_or(Err(ArchiveError::Corrupt));
        test_point::opened();
        opened
    }

    fn list(
        file: File,
        size: u64,
        cancel: &'c AtomicBool,
        bounds: Bounds,
    ) -> Result<Self, ArchiveError> {
        test_point::reached(cancel);
        let mut source = Source::new(file, size, cancel);
        let password = Password::empty();
        source.deadline = Some(Instant::now() + test_point::list_time());
        let archive = Archive::read_with_memory_limit(&mut source, &password, MAX_7Z_HEADER_KIB);
        source.deadline = None;
        let archive = archive.map_err(|e| {
            // The library wraps the error of the source, or replaces it: only the source knows why it stopped.
            source.stopped.take().unwrap_or_else(|| match error_of(e) {
                ArchiveError::TooMuchMemory => ArchiveError::HeaderTooLarge,
                other => other,
            })
        })?;
        if archive.files.len() > bounds.entries {
            return Err(ArchiveError::TooManyEntries);
        }
        let blocks = blocks_of_entries(&archive, &password, &mut source);
        Ok(Self {
            archive,
            source,
            blocks,
            bounds,
            cancel,
        })
    }

    /// Another handle on the file being decoded, which may no longer be the one at its path. Its position is shared, which
    /// the decoding does not mind.
    pub fn file(&self) -> io::Result<File> {
        self.source.file.try_clone()
    }

    /// The whole list, in archive order.
    pub fn listed(&self) -> impl Iterator<Item = Listed<'_>> {
        self.archive
            .files
            .iter()
            .enumerate()
            .map(|(index, f)| Listed {
                index,
                path: &f.name,
                kind: if f.is_anti_item {
                    ListedKind::Deletion
                } else if f.has_windows_attributes && is_link(f.windows_attributes) {
                    ListedKind::Link
                } else if f.is_directory {
                    ListedKind::Folder
                } else {
                    ListedKind::File
                },
                size: f.size,
                crc32: u32::try_from(f.crc).ok().filter(|_| f.has_crc),
                mtime: f
                    .has_last_modified_date
                    .then(|| u64::from(f.last_modified_date).checked_sub(UNIX_EPOCH_NT))
                    .flatten()
                    .map(|t| u128::from(t) * 100),
            })
    }

    /// Files whose name satisfies `accept`, in archive order, `max` at most: folders, links, deletion marks and names
    /// that are no file name are skipped, as in a `.zip`.
    pub fn accepted(&self, accept: impl Fn(&str) -> bool, max: usize) -> Vec<ArchiveEntry> {
        self.accepted_by(|_, name| accept(name), max)
    }

    /// Same; `accept` gets the whole name too, as the archive holds it.
    pub fn accepted_by(
        &self,
        accept: impl Fn(&[u8], &str) -> bool,
        max: usize,
    ) -> Vec<ArchiveEntry> {
        self.listed()
            .filter(|f| f.kind == ListedKind::File)
            .filter_map(|f| {
                let raw = f.path.as_bytes();
                let name = entry_file_name(raw).filter(|n| accept(raw, n))?;
                Some(ArchiveEntry {
                    index: f.index,
                    name,
                    declared: f.size,
                })
            })
            .take(max)
            .collect()
    }

    /// Writes the content of `entry` to `out`; on error `out` holds anything. In a solid archive the entries before
    /// it are decoded and dropped, in the same pass, and count in `progress` (`done`, `total`).
    pub fn extract(
        &mut self,
        entry: &ArchiveEntry,
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<(), ArchiveError> {
        let total = self.pass_size(&[entry])?;
        self.extract_each(&[entry], &mut |_, fill| fill(out), &mut |done, _| {
            progress(done, total);
        })
    }

    /// Bytes [`Self::extract_each`] will decode. Every bound on the declared properties is checked here.
    pub fn pass_size(&self, wanted: &[&ArchiveEntry]) -> Result<u64, ArchiveError> {
        let passes = self.passes(wanted)?;
        Ok(passes.iter().map(|p| p.size).sum())
    }

    /// The blocks to decode, each once, up to its last wanted entry.
    fn passes(&self, wanted: &[&ArchiveEntry]) -> Result<Vec<Pass>, ArchiveError> {
        let mut passes: Vec<Pass> = Vec::new();
        // Pass of each block: a DOS game may have tens of thousands of blocks, one per file.
        let mut pass_of = vec![None; self.archive.blocks.len()];
        for (k, entry) in wanted.iter().enumerate() {
            let file = self
                .archive
                .files
                .get(entry.index)
                .ok_or(ArchiveError::Corrupt)?;
            if !file.has_stream {
                // An empty file: nothing is stored for it.
                if file.size != 0 {
                    return Err(ArchiveError::Corrupt);
                }
                continue;
            }
            let block = self.blocks.get(entry.index).copied().flatten();
            let block = block.ok_or(ArchiveError::Corrupt)?;
            let known = pass_of.get_mut(block).ok_or(ArchiveError::Corrupt)?;
            match *known {
                Some(pass) => {
                    let pass: &mut Pass = &mut passes[pass];
                    pass.wanted.push((entry.index, k));
                }
                None => {
                    check_block(&self.archive.blocks[block])?;
                    *known = Some(passes.len());
                    passes.push(Pass {
                        block,
                        wanted: vec![(entry.index, k)],
                        size: 0,
                    });
                }
            }
            if file.size > self.bounds.entry {
                return Err(ArchiveError::ContentTooLarge);
            }
        }
        for pass in &mut passes {
            pass.wanted.sort_unstable();
        }
        for (index, (file, block)) in self.archive.files.iter().zip(&self.blocks).enumerate() {
            let Some(pass) = block.and_then(|b| *pass_of.get(b)?) else {
                continue;
            };
            let pass = &mut passes[pass];
            if pass.wanted.last().is_some_and(|(last, _)| index <= *last) {
                pass.size = pass.size.saturating_add(file.size);
            }
        }
        if passes.iter().any(|p| p.size > self.bounds.block) {
            return Err(ArchiveError::ContentTooLarge);
        }
        passes.sort_by_key(|p| p.block);
        Ok(passes)
    }

    /// Decodes the `wanted` entries, a solid block once for all of them. `write(k, fill)` is called once for each, in
    /// archive order: it gives `fill` the output of `wanted[k]` and returns what `fill` returned. `progress(done, k)`:
    /// bytes decoded so far, entry `k` being the current or next one.
    pub fn extract_each(
        &mut self,
        wanted: &[&ArchiveEntry],
        write: &mut dyn FnMut(usize, &mut Fill<'_>) -> Result<(), ArchiveError>,
        progress: &mut dyn FnMut(u64, usize),
    ) -> Result<(), ArchiveError> {
        catch_unwind(AssertUnwindSafe(|| self.decode(wanted, write, progress))).unwrap_or_else(
            |payload| {
                crash::go_on(payload);
                Err(ArchiveError::Corrupt)
            },
        )
    }

    fn decode(
        &mut self,
        wanted: &[&ArchiveEntry],
        write: &mut dyn FnMut(usize, &mut Fill<'_>) -> Result<(), ArchiveError>,
        progress: &mut dyn FnMut(u64, usize),
    ) -> Result<(), ArchiveError> {
        let passes = self.passes(wanted)?;
        for (k, entry) in wanted.iter().enumerate() {
            if !self.archive.files[entry.index].has_stream {
                write(k, &mut |_| Ok(()))?;
            }
        }
        let password = Password::empty();
        let cancel = self.cancel;
        let mut buf = vec![0; CHUNK];
        let mut done = 0;
        for pass in &passes {
            let mut next = pass.wanted.iter().copied().peekable();
            if let Some((_, k)) = next.peek() {
                progress(done, *k);
            }
            let files = &self.archive.files;
            let mut outcome = None;
            let decoded = decoder(pass.block, &self.archive, &password, &mut self.source)
                .for_each_entries(&mut |entry, stream| {
                    let Some(&(index, k)) = next.peek() else {
                        return Ok(false);
                    };
                    let is_wanted = std::ptr::eq(entry, &files[index]);
                    // Every entry is read to its end here: the library would drain what is left without any
                    // cancellation, and it checks the CRC32 on the read that returns 0.
                    let copied = if is_wanted {
                        next.next();
                        write(k, &mut |out| {
                            copy_entry(stream, entry.size, &mut buf, cancel, &mut |chunk| {
                                test_point::written()
                                    .and_then(|()| out.write_all(chunk))
                                    .map_err(write_error)?;
                                done += chunk.len() as u64;
                                progress(done, k);
                                Ok(())
                            })
                        })
                    } else {
                        copy_entry(stream, entry.size, &mut buf, cancel, &mut |chunk| {
                            done += chunk.len() as u64;
                            progress(done, k);
                            Ok(())
                        })
                    };
                    if copied.is_err() || next.peek().is_none() {
                        outcome = Some(copied);
                        return Ok(false);
                    }
                    Ok(true)
                });
            match outcome {
                // What the library says after a failure of ours is only a consequence of it.
                Some(Err(e)) => return Err(e),
                Some(Ok(())) => {
                    decoded.map_err(error_of)?;
                }
                None => return Err(decoded.err().map_or(ArchiveError::Corrupt, error_of)),
            }
        }
        Ok(())
    }
}

/// One block, with the wanted entries it holds: index in the archive, position in the request.
struct Pass {
    block: usize,
    wanted: Vec<(usize, usize)>,
    /// Bytes decoded, skipped entries included.
    size: u64,
}

/// Gives the `declared` bytes of `stream` to `sink`, by bounded chunks: a few packed bytes can expand to hundreds of
/// MiB, so the reads of the archive are not enough to notice a cancellation. More or fewer bytes are an error.
fn copy_entry(
    stream: &mut dyn Read,
    declared: u64,
    buf: &mut [u8],
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), ArchiveError>,
) -> Result<(), ArchiveError> {
    let mut left = declared;
    loop {
        test_point::reached(cancel);
        if is_cancelled(cancel) {
            return Err(ArchiveError::Cancelled);
        }
        let n = match stream.read(buf) {
            Ok(0) if left == 0 => return Ok(()),
            Ok(0) => return Err(ArchiveError::Corrupt),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(error_of_io(e)),
        };
        left = left.checked_sub(n as u64).ok_or(ArchiveError::Corrupt)?;
        sink(&buf[..n])?;
    }
}

pub(crate) fn is_cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

/// A failure to write the extracted file, or to create its folder.
pub(crate) fn write_error(error: io::Error) -> ArchiveError {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => ArchiveError::DiskFull,
        _ => read_error(error),
    }
}

/// Keeps the code of the system or the kind only: a wrapped error may quote a path (those of `tempfile` do).
pub(crate) fn read_error(error: io::Error) -> ArchiveError {
    ArchiveError::Io(match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => error.kind().into(),
    })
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

fn error_of(error: sevenz_rust2::Error) -> ArchiveError {
    use sevenz_rust2::Error;
    match error {
        Error::MaxMemLimited { .. } => ArchiveError::TooMuchMemory,
        Error::PasswordRequired | Error::MaybeBadPassword(_) => ArchiveError::Encrypted,
        Error::UnsupportedCompressionMethod(m) if m == EncoderMethod::AES256_SHA256.name() => {
            ArchiveError::Encrypted
        }
        // An unknown method comes as the `Debug` text of its id.
        Error::UnsupportedCompressionMethod(m) if m.starts_with('[') => {
            ArchiveError::UnsupportedMethod("unknown method".to_owned())
        }
        Error::UnsupportedCompressionMethod(m) => ArchiveError::UnsupportedMethod(m),
        Error::Io(e, _) | Error::FileOpen(e, _) => error_of_io(e),
        _ => ArchiveError::Corrupt,
    }
}

/// An error of the system is reported as it is; everything else was raised while decoding.
fn error_of_io(error: io::Error) -> ArchiveError {
    if error.raw_os_error().is_some() {
        return read_error(error);
    }
    match error.downcast::<sevenz_rust2::Error>() {
        Ok(inner) => error_of(inner),
        Err(_) => ArchiveError::Corrupt,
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
            format!("unknown method {hex}")
        },
        |m| m.name().to_owned(),
    )
}

/// What the declared coders of a block allow (design v8.1 §2.1). The library is laxer on every point: it counts a
/// dictionary at the size of the data, allows four times its limit per block, and chains compressors.
fn check_block(block: &Block) -> Result<(), ArchiveError> {
    let unsupported = |what: String| Err(ArchiveError::UnsupportedMethod(what));
    let coders = &block.coders;
    if coders
        .iter()
        .any(|c| c.encoder_method_id() == EncoderMethod::ID_AES256_SHA256)
    {
        return Err(ArchiveError::Encrypted);
    }
    if coders.len() > MAX_7Z_CODERS {
        return unsupported(format!("{} chained methods", coders.len()));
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
            return unsupported(method_name(coder));
        };
        let Some(declared) = declared else {
            return unsupported(format!("{} badly declared", method_name(coder)));
        };
        memory = memory.saturating_add(declared);
        roles.push(role);
    }
    if memory > MAX_7Z_DECODER_KIB as u64 * 1024 {
        return Err(ArchiveError::TooMuchMemory);
    }
    if let Some((inner, outer)) = fed_compressor(block, &roles) {
        let name = |i: usize| coders.get(i).map(method_name).unwrap_or_default();
        return unsupported(format!("{} then {}", name(inner), name(outer)));
    }
    Ok(())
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
    stopped: Option<ArchiveError>,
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
            self.stopped = Some(ArchiveError::Cancelled);
            return Err(io::Error::other("canceled"));
        }
        self.reads = self.reads.wrapping_add(1);
        if (refill || self.reads.is_multiple_of(256))
            && self.deadline.is_some_and(|d| Instant::now() >= d)
        {
            self.stopped = Some(ArchiveError::ListTooLong);
            return Err(io::Error::other("too long"));
        }
        Ok(())
    }
}

impl Read for Source<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let end = self.buf_start + self.buf.len() as u64;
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

/// Opens `path` and checks that it is a regular file. On Unix the open is non-blocking, so a FIFO does not hang the
/// launch (no effect on regular files).
pub(crate) fn open_regular(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// Where unit tests make the dependency panic, cancel between two reads, fill the disk or shorten the time to list.
/// Nothing outside tests.
pub(crate) mod test_point {
    use std::io;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    #[cfg(not(test))]
    pub(crate) fn reached(_: &AtomicBool) {}

    #[cfg(not(test))]
    pub(super) fn opened() {}

    #[cfg(test)]
    pub(super) fn opened() {
        if let Some(other) = OPENED.take() {
            other();
        }
    }

    #[cfg(not(test))]
    pub(crate) fn written() -> io::Result<()> {
        Ok(())
    }

    #[cfg(not(test))]
    pub(super) fn list_time() -> Duration {
        crate::archive::MAX_7Z_LIST_TIME
    }

    #[cfg(test)]
    pub(super) fn list_time() -> Duration {
        LIST_TIME.get()
    }

    #[cfg(test)]
    thread_local! {
        /// What another program does, once, when an archive has just been opened.
        pub(crate) static OPENED: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
            const { std::cell::RefCell::new(None) };
        pub(crate) static COUNT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        pub(crate) static CANCEL_AT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        pub(crate) static PANIC_AT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// Error of the second write.
        pub(crate) static WRITE_ERROR: std::cell::Cell<Option<io::ErrorKind>> =
            const { std::cell::Cell::new(None) };
        pub(crate) static WRITES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        pub(crate) static LIST_TIME: std::cell::Cell<Duration> =
            const { std::cell::Cell::new(crate::archive::MAX_7Z_LIST_TIME) };
    }

    #[cfg(test)]
    pub(crate) fn reached(cancel: &AtomicBool) {
        let n = COUNT.get() + 1;
        COUNT.set(n);
        if n == CANCEL_AT.get() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        assert!(n != PANIC_AT.get(), "test panic");
    }

    #[cfg(test)]
    pub(crate) fn written() -> io::Result<()> {
        WRITES.set(WRITES.get() + 1);
        match WRITE_ERROR.get() {
            Some(kind) if WRITES.get() == 2 => Err(kind.into()),
            _ => Ok(()),
        }
    }
}
