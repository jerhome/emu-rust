//! `.7z` archives for tests (ADR 0027), always from synthetic bytes. Include with
//! `#[path = "../../../tests/support/sevenz.rs"] mod sevenz;` from a crate's integration tests; that crate needs
//! `sevenz-rust2` (feature `compress`) and `crc32fast`.
//!
//! - [`write`]: ordinary archives, made by the writer of `sevenz-rust2`;
//! - [`RawArchive`]: hand-built headers, for everything that writer cannot produce. Start from
//!   [`RawArchive::stored`] or from a ready-made function ([`encrypted_data`], [`bcj2`]…), change the public
//!   fields, then [`RawArchive::build`];
//! - [`corpus`], [`truncated`], [`patched`], [`repair_crcs`], [`mutated`]: damaged archives, reproducible.
//!
//! What `sevenz-rust2` does with each kind is checked in `crates/emu-library/tests/sevenz_support.rs`.
#![allow(dead_code)]

use std::io::Cursor;
use std::ops::Range;

use sevenz_rust2::encoder_options::{Lzma2Options, LzmaOptions, PpmdOptions};
use sevenz_rust2::{
    Archive, ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, Password,
    SourceReader,
};

/// Length of the signature and start header, before the packed streams.
pub const PACKED_START: usize = 32;

/// LZMA2 property bytes: declared dictionary size.
pub const LZMA2_192_MIB: u8 = 31;
pub const LZMA2_256_MIB: u8 = 32;
pub const LZMA2_384_MIB: u8 = 33;

/// Attributes 7-Zip stores for a Unix symbolic link (`S_IFLNK | 0777`, extension flag `0x8000`).
pub const ATTR_UNIX_SYMLINK: u32 = 0xA1FF_8020;
/// Attributes of a Windows reparse point (`FILE_ATTRIBUTE_REPARSE_POINT`).
pub const ATTR_WINDOWS_REPARSE_POINT: u32 = 0x0000_0420;

// ---------------------------------------------------------------------------------------------------------------
// Ordinary archives
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Copy,
    Lzma,
    Lzma2,
    Ppmd,
    Deflate,
    Bzip2,
    /// x86 filter, then LZMA2: what 7-Zip does with an executable.
    BcjLzma2,
}

impl Method {
    pub const ALL: [Method; 7] = [
        Method::Copy,
        Method::Lzma,
        Method::Lzma2,
        Method::Ppmd,
        Method::Deflate,
        Method::Bzip2,
        Method::BcjLzma2,
    ];

    fn configuration(self) -> Vec<EncoderConfiguration> {
        // Small dictionaries and models: the encoders would otherwise take tens of MiB per test.
        let lzma2 = || EncoderConfiguration::from(Lzma2Options::from_level(1));
        match self {
            Method::Copy => vec![EncoderMethod::COPY.into()],
            Method::Lzma => vec![LzmaOptions::from_level(1).into()],
            Method::Lzma2 => vec![lzma2()],
            Method::Ppmd => vec![PpmdOptions::from_order_memory_size(6, 1 << 20).into()],
            Method::Deflate => vec![EncoderMethod::DEFLATE.into()],
            Method::Bzip2 => vec![EncoderMethod::BZIP2.into()],
            // The first method is the one next to the file.
            Method::BcjLzma2 => vec![lzma2(), EncoderMethod::BCJ_X86_FILTER.into()],
        }
    }
}

/// An archive as 7-Zip would make it. `solid`: every file in one folder, otherwise one folder per file.
/// `files` are `(name, content)`; `dirs` are stored after them, without data.
pub fn write(method: Method, solid: bool, files: &[(&str, &[u8])], dirs: &[&str]) -> Vec<u8> {
    let mut writer = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    writer.set_content_methods(method.configuration());
    if solid && !files.is_empty() {
        let entries = files
            .iter()
            .map(|(name, _)| ArchiveEntry::new_file(name))
            .collect();
        let readers = files
            .iter()
            .map(|(_, data)| SourceReader::new(*data))
            .collect::<Vec<_>>();
        writer.push_archive_entries(entries, readers).unwrap();
    } else {
        for (name, data) in files {
            writer
                .push_archive_entry(ArchiveEntry::new_file(name), Some(*data))
                .unwrap();
        }
    }
    for name in dirs {
        writer
            .push_archive_entry(ArchiveEntry::new_directory(name), None::<&[u8]>)
            .unwrap();
    }
    writer.finish().unwrap().into_inner()
}

// ---------------------------------------------------------------------------------------------------------------
// Hand-built archives
// ---------------------------------------------------------------------------------------------------------------

/// One coder of a folder: method id, properties, number of input streams (4 for BCJ2, else 1).
#[derive(Debug, Clone)]
pub struct Coder {
    pub id: Vec<u8>,
    pub props: Vec<u8>,
    pub inputs: u64,
}

impl Coder {
    pub fn new(method: EncoderMethod, props: &[u8]) -> Self {
        Self::with_id(method.id(), props)
    }

    pub fn with_id(id: &[u8], props: &[u8]) -> Self {
        Self {
            id: id.to_vec(),
            props: props.to_vec(),
            inputs: 1,
        }
    }

    pub fn copy() -> Self {
        Self::new(EncoderMethod::COPY, &[])
    }

    /// The AES-256 coder with the properties 7-Zip writes (2^19 rounds, 8-byte IV).
    pub fn aes() -> Self {
        Self::new(
            EncoderMethod::AES256_SHA256,
            &[0x53, 0x07, 1, 2, 3, 4, 5, 6, 7, 8],
        )
    }
}

/// `data` compressed by a real encoder: its coder and its packed stream, to be put in a [`Folder`].
pub fn compress(method: Method, data: &[u8]) -> (Coder, Vec<u8>) {
    let bytes = write(method, false, &[("x", data)], &[]);
    let archive = Archive::read(&mut Cursor::new(&bytes), &Password::empty()).unwrap();
    let coders = &archive.blocks[0].coders;
    assert_eq!(coders.len(), 1, "{method:?} needs a single coder");
    let len = archive.pack_sizes()[0] as usize;
    (
        Coder::with_id(coders[0].encoder_method_id(), coders[0].properties()),
        bytes[PACKED_START..PACKED_START + len].to_vec(),
    )
}

/// A folder (a "block" for `sevenz-rust2`). As in 7-Zip, coder 0 gives the final output.
#[derive(Debug, Clone)]
pub struct Folder {
    pub coders: Vec<Coder>,
    /// `(input stream, output stream)`: the output feeds the input.
    pub bind_pairs: Vec<(u64, u64)>,
    /// Input stream fed by each packed stream.
    pub packed_inputs: Vec<u64>,
    pub packed: Vec<Vec<u8>>,
    /// Declared output size of each coder.
    pub sizes: Vec<u64>,
    /// How many of the archive's entries with data are in this folder.
    pub entries: usize,
}

impl Folder {
    /// Single-input coders in a row: `coders[i + 1]` feeds `coders[i]`, the last one reads `packed`.
    /// Every coder declares `size` bytes of output.
    pub fn chain(coders: Vec<Coder>, packed: Vec<u8>, size: u64, entries: usize) -> Self {
        let n = coders.len() as u64;
        Self {
            bind_pairs: (1..n).map(|i| (i - 1, i)).collect(),
            packed_inputs: vec![n - 1],
            packed: vec![packed],
            sizes: vec![size; coders.len()],
            coders,
            entries,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Has data in a folder.
    File,
    EmptyFile,
    Dir,
    /// Deletion mark of an update archive.
    Anti,
}

#[derive(Debug, Clone)]
pub struct Entry {
    /// UTF-16 units, written as they are.
    pub name: Vec<u16>,
    pub kind: Kind,
    /// Declared size. That of the LAST file of a folder is not stored in a 7z: readers deduce it from
    /// `Folder::sizes[0]`.
    pub size: u64,
    pub crc: Option<u32>,
    pub attributes: Option<u32>,
}

impl Entry {
    pub fn file(name: &str, data: &[u8]) -> Self {
        Self {
            size: data.len() as u64,
            crc: Some(crc32fast::hash(data)),
            ..Self::without_data(name, Kind::File)
        }
    }

    pub fn without_data(name: &str, kind: Kind) -> Self {
        Self {
            name: name.encode_utf16().collect(),
            kind,
            size: 0,
            crc: None,
            attributes: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderForm {
    Plain,
    /// Compressed, what 7-Zip does as soon as there are several files.
    Lzma,
    /// Behind an AES coder ("encrypt file names"). The bytes are not really encrypted.
    Aes,
    /// Behind a method emu-rust does not read (its id only: the bytes are not compressed).
    Zstd,
    /// Behind that many PPMd coders in a row: little memory, a very long time.
    PpmdChain(usize),
    Bzip2,
}

/// A whole archive. Entries with data are taken by the folders in order.
#[derive(Debug, Clone)]
pub struct RawArchive {
    pub folders: Vec<Folder>,
    pub entries: Vec<Entry>,
    pub header: HeaderForm,
}

impl RawArchive {
    pub fn new(folders: Vec<Folder>, entries: Vec<Entry>) -> Self {
        Self {
            folders,
            entries,
            header: HeaderForm::Plain,
        }
    }

    /// Uncompressed files, all in one folder.
    pub fn stored(files: &[(&str, &[u8])]) -> Self {
        let data = files
            .iter()
            .flat_map(|(_, d)| d.iter().copied())
            .collect::<Vec<u8>>();
        let size = data.len() as u64;
        let folder = Folder::chain(vec![Coder::copy()], data, size, files.len());
        let entries = files.iter().map(|(n, d)| Entry::file(n, d)).collect();
        Self::new(vec![folder], entries)
    }

    /// One file in one folder.
    pub fn single(name: &str, data: &[u8], folder: Folder) -> Self {
        Self::new(vec![folder], vec![Entry::file(name, data)])
    }

    pub fn build(&self) -> Vec<u8> {
        let mut packs: Vec<u8> = self
            .folders
            .iter()
            .flat_map(|f| f.packed.iter().flatten().copied())
            .collect();
        let plain = self.plain_header();
        let header = match self.header {
            HeaderForm::Plain => plain,
            HeaderForm::Lzma => {
                let (coder, packed) = compress(Method::Lzma, &plain);
                encoded_header(&mut packs, coder, packed, &plain)
            }
            HeaderForm::Bzip2 => {
                let (coder, packed) = compress(Method::Bzip2, &plain);
                encoded_header(&mut packs, coder, packed, &plain)
            }
            HeaderForm::Aes => {
                let mut hidden: Vec<u8> = plain.iter().map(|b| b ^ 0x5A).collect();
                hidden.resize(hidden.len().next_multiple_of(16), 0);
                encoded_header(&mut packs, Coder::aes(), hidden, &plain)
            }
            HeaderForm::Zstd => {
                let coder = Coder::with_id(EncoderMethod::ID_ZSTD, &[]);
                encoded_header(&mut packs, coder, plain.clone(), &plain)
            }
            HeaderForm::PpmdChain(count) => {
                let (mut coders, mut sizes, mut packed) = (Vec::new(), Vec::new(), plain.clone());
                for _ in 0..count {
                    sizes.push(packed.len() as u64);
                    let (coder, smaller) = compress(Method::Ppmd, &packed);
                    coders.push(coder);
                    packed = smaller;
                }
                let mut folder = Folder::chain(coders, packed, 0, 1);
                folder.sizes = sizes;
                encoded_header_in(&mut packs, folder, &plain)
            }
        };
        assemble(&packs, &header)
    }

    fn plain_header(&self) -> Vec<u8> {
        let mut out = vec![0x01]; // kHeader
        if !self.folders.is_empty() {
            out.push(0x04); // kMainStreamsInfo
            write_pack_and_folders(&mut out, 0, &self.folders, None);
            self.write_sub_streams(&mut out);
            out.push(0x00);
        }
        self.write_files(&mut out);
        out.push(0x00);
        out
    }

    fn write_sub_streams(&self, out: &mut Vec<u8>) {
        out.push(0x08); // kSubStreamsInfo
        out.push(0x0D); // kNumUnpackStream
        for f in &self.folders {
            number(out, f.entries as u64);
        }
        let files: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.kind == Kind::File)
            .collect();
        out.push(0x09); // kSize
        let mut first = 0;
        for f in &self.folders {
            for e in files.iter().skip(first).take(f.entries.saturating_sub(1)) {
                number(out, e.size);
            }
            first += f.entries;
        }
        if files.iter().any(|e| e.crc.is_some()) {
            out.push(0x0A); // kCRC
            defined(out, files.iter().map(|e| e.crc.is_some()));
            for crc in files.iter().filter_map(|e| e.crc) {
                out.extend_from_slice(&crc.to_le_bytes());
            }
        }
        out.push(0x00);
    }

    fn write_files(&self, out: &mut Vec<u8>) {
        out.push(0x05); // kFilesInfo
        number(out, self.entries.len() as u64);
        let empty: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.kind != Kind::File)
            .collect();
        if !empty.is_empty() {
            let mut p = Vec::new();
            bits(&mut p, self.entries.iter().map(|e| e.kind != Kind::File));
            property(out, 0x0E, &p);
            let mut p = Vec::new();
            bits(&mut p, empty.iter().map(|e| e.kind != Kind::Dir));
            property(out, 0x0F, &p);
            if empty.iter().any(|e| e.kind == Kind::Anti) {
                let mut p = Vec::new();
                bits(&mut p, empty.iter().map(|e| e.kind == Kind::Anti));
                property(out, 0x10, &p);
            }
        }
        let mut p = vec![0]; // not external
        for unit in self.entries.iter().flat_map(|e| e.name.iter().chain(&[0])) {
            p.extend_from_slice(&unit.to_le_bytes());
        }
        property(out, 0x11, &p);
        if self.entries.iter().any(|e| e.attributes.is_some()) {
            let mut p = Vec::new();
            defined(&mut p, self.entries.iter().map(|e| e.attributes.is_some()));
            p.push(0); // not external
            for a in self.entries.iter().filter_map(|e| e.attributes) {
                p.extend_from_slice(&a.to_le_bytes());
            }
            property(out, 0x15, &p);
        }
        out.push(0x00);
    }
}

/// Appends the packed header to `packs` and returns the small header that describes it.
fn encoded_header(packs: &mut Vec<u8>, coder: Coder, packed: Vec<u8>, plain: &[u8]) -> Vec<u8> {
    let folder = Folder::chain(vec![coder], packed, plain.len() as u64, 1);
    encoded_header_in(packs, folder, plain)
}

fn encoded_header_in(packs: &mut Vec<u8>, folder: Folder, plain: &[u8]) -> Vec<u8> {
    let position = packs.len() as u64;
    packs.extend_from_slice(&folder.packed[0]);
    let mut out = vec![0x17]; // kEncodedHeader
    write_pack_and_folders(&mut out, position, &[folder], Some(crc32fast::hash(plain)));
    out.push(0x00);
    out
}

fn write_pack_and_folders(out: &mut Vec<u8>, position: u64, folders: &[Folder], crc: Option<u32>) {
    let packed: Vec<&Vec<u8>> = folders.iter().flat_map(|f| &f.packed).collect();
    out.push(0x06); // kPackInfo
    number(out, position);
    number(out, packed.len() as u64);
    out.push(0x09); // kSize
    for p in &packed {
        number(out, p.len() as u64);
    }
    out.push(0x00);

    out.push(0x07); // kUnpackInfo
    out.push(0x0B); // kFolder
    number(out, folders.len() as u64);
    out.push(0); // not external
    for f in folders {
        number(out, f.coders.len() as u64);
        for c in &f.coders {
            let complex = c.inputs != 1;
            let flags = u8::from(complex) << 4 | u8::from(!c.props.is_empty()) << 5;
            out.push(c.id.len() as u8 | flags);
            out.extend_from_slice(&c.id);
            if complex {
                number(out, c.inputs);
                number(out, 1);
            }
            if !c.props.is_empty() {
                number(out, c.props.len() as u64);
                out.extend_from_slice(&c.props);
            }
        }
        for (input, output) in &f.bind_pairs {
            number(out, *input);
            number(out, *output);
        }
        if f.packed_inputs.len() > 1 {
            for i in &f.packed_inputs {
                number(out, *i);
            }
        }
    }
    out.push(0x0C); // kCodersUnpackSize
    for size in folders.iter().flat_map(|f| &f.sizes) {
        number(out, *size);
    }
    if let Some(crc) = crc {
        out.extend_from_slice(&[0x0A, 1]); // kCRC, all defined
        out.extend_from_slice(&crc.to_le_bytes());
    }
    out.push(0x00);
}

/// 7z variable-length number.
fn number(out: &mut Vec<u8>, value: u64) {
    let extra = (0..8)
        .find(|n| value < 1u64 << (7 * (n + 1)))
        .unwrap_or(8usize);
    let marker = !(0xFFu16 >> extra) as u8;
    let high = if extra < 8 { value >> (8 * extra) } else { 0 };
    out.push(marker | high as u8);
    out.extend_from_slice(&value.to_le_bytes()[..extra]);
}

fn bits(out: &mut Vec<u8>, values: impl Iterator<Item = bool>) {
    for (i, v) in values.enumerate() {
        if i % 8 == 0 {
            out.push(0);
        }
        if v && let Some(last) = out.last_mut() {
            *last |= 0x80 >> (i % 8);
        }
    }
}

/// "All defined" flag, or the bit list when some are not.
fn defined(out: &mut Vec<u8>, values: impl Iterator<Item = bool> + Clone) {
    if values.clone().all(|v| v) {
        out.push(1);
    } else {
        out.push(0);
        bits(out, values);
    }
}

fn property(out: &mut Vec<u8>, id: u8, content: &[u8]) {
    out.push(id);
    number(out, content.len() as u64);
    out.extend_from_slice(content);
}

/// Signature, start header (CRCs right), packed streams, header.
fn assemble(packs: &[u8], header: &[u8]) -> Vec<u8> {
    let mut start = Vec::new();
    start.extend_from_slice(&(packs.len() as u64).to_le_bytes());
    start.extend_from_slice(&(header.len() as u64).to_le_bytes());
    start.extend_from_slice(&crc32fast::hash(header).to_le_bytes());
    let mut out = b"7z\xBC\xAF\x27\x1C\x00\x04".to_vec();
    out.extend_from_slice(&crc32fast::hash(&start).to_le_bytes());
    out.extend_from_slice(&start);
    out.extend_from_slice(packs);
    out.extend_from_slice(header);
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Ready-made special archives
// ---------------------------------------------------------------------------------------------------------------

/// A readable LZMA2 file whose coder declares the dictionary of `property` (`LZMA2_384_MIB`…). `sevenz-rust2`
/// counts no more than the folder's declared size: set `folders[0].sizes[0]` too to make it count the dictionary.
pub fn declared_dictionary(name: &str, data: &[u8], property: u8) -> RawArchive {
    let (mut coder, packed) = compress(Method::Lzma2, data);
    coder.props = vec![property];
    let folder = Folder::chain(vec![coder], packed, data.len() as u64, 1);
    RawArchive::single(name, data, folder)
}

/// x86 code split by BCJ2 as 7-Zip does: BCJ2 fed by LZMA2 (main), LZMA (calls), LZMA (jumps) and the raw range
/// coder stream. Returns the archive and the content it decodes to: one converted `CALL`, one converted `JMP`.
pub fn bcj2(name: &str) -> (RawArchive, Vec<u8>) {
    const CALL_TARGET: u32 = 0x0040_1000;
    const JUMP_TARGET: u32 = 0x0040_2000;
    let mut content = vec![0x90; 16];
    for (opcode, target) in [(0xE8, CALL_TARGET), (0xE9, JUMP_TARGET)] {
        content.push(opcode);
        // x86 stores the distance from the end of the instruction; BCJ2 stores the target, big-endian.
        let end = content.len() as u32 + 4;
        content.extend_from_slice(&target.wrapping_sub(end).to_le_bytes());
        content.extend_from_slice(&[0x90; 16]);
    }
    let mut main = vec![0x90; 16];
    for opcode in [0xE8, 0xE9] {
        main.push(opcode);
        main.extend_from_slice(&[0x90; 16]);
    }
    // Two "converted" bits, both at probability 1/2: 0x7FFFFC00 + 0x40000000.
    let range_coder = vec![0x00, 0xBF, 0xFF, 0xFC, 0x00];

    let mut coder = Coder::new(EncoderMethod::BCJ2_FILTER, &[]);
    coder.inputs = 4;
    let (main_coder, main_packed) = compress(Method::Lzma2, &main);
    let (call_coder, call_packed) = compress(Method::Lzma, &CALL_TARGET.to_be_bytes());
    let (jump_coder, jump_packed) = compress(Method::Lzma, &JUMP_TARGET.to_be_bytes());
    let folder = Folder {
        coders: vec![coder, main_coder, call_coder, jump_coder],
        bind_pairs: vec![(0, 1), (1, 2), (2, 3)],
        packed_inputs: vec![4, 5, 6, 3],
        packed: vec![main_packed, call_packed, jump_packed, range_coder],
        sizes: vec![content.len() as u64, main.len() as u64, 4, 4],
        entries: 1,
    };
    (RawArchive::single(name, &content, folder), content)
}

/// [`bcj2`] with dictionaries of 192 + 64 + 64 MiB: each one is accepted, their sum is over 264 MiB.
pub fn dictionaries_over_the_sum(name: &str) -> (RawArchive, Vec<u8>) {
    let (mut archive, content) = bcj2(name);
    let coders = &mut archive.folders[0].coders;
    coders[1].props = vec![LZMA2_192_MIB];
    for c in &mut coders[2..] {
        c.props[1..5].copy_from_slice(&(64u32 << 20).to_le_bytes());
    }
    (archive, content)
}

/// LZMA2 fed by Deflate.
pub fn chained_compressors(name: &str, data: &[u8]) -> RawArchive {
    let (outer, middle) = compress(Method::Lzma2, data);
    let (inner, packed) = compress(Method::Deflate, &middle);
    let mut folder = Folder::chain(vec![outer, inner], packed, data.len() as u64, 1);
    folder.sizes[1] = middle.len() as u64;
    RawArchive::single(name, data, folder)
}

/// `method` (LZMA, LZMA2 or PPMd) with its last property byte missing.
pub fn short_properties(name: &str, data: &[u8], method: Method) -> RawArchive {
    let (mut coder, packed) = compress(method, data);
    coder.props.pop();
    let folder = Folder::chain(vec![coder], packed, data.len() as u64, 1);
    RawArchive::single(name, data, folder)
}

/// `count` COPY coders in a row; the content is readable.
pub fn many_coders(name: &str, data: &[u8], count: usize) -> RawArchive {
    let folder = Folder::chain(
        vec![Coder::copy(); count],
        data.to_vec(),
        data.len() as u64,
        1,
    );
    RawArchive::single(name, data, folder)
}

/// One file behind the coder of a method (its id only: the packed bytes are `data` itself).
pub fn with_method_id(name: &str, data: &[u8], id: &[u8]) -> RawArchive {
    let folder = Folder::chain(
        vec![Coder::with_id(id, &[])],
        data.to_vec(),
        data.len() as u64,
        1,
    );
    RawArchive::single(name, data, folder)
}

/// Zstandard, as written by the "zstd" builds of 7-Zip.
pub fn zstd_method(name: &str, data: &[u8]) -> RawArchive {
    with_method_id(name, data, EncoderMethod::ID_ZSTD)
}

/// Names readable, data behind an AES coder (LZMA2 fed by AES, as 7-Zip does).
pub fn encrypted_data(name: &str, data: &[u8]) -> RawArchive {
    let (coder, mut packed) = compress(Method::Lzma2, data);
    let inner = packed.len() as u64;
    packed.resize(packed.len().next_multiple_of(16), 0);
    packed.iter_mut().for_each(|b| *b ^= 0x5A);
    let mut folder = Folder::chain(vec![coder, Coder::aes()], packed, data.len() as u64, 1);
    folder.sizes[1] = inner;
    RawArchive::single(name, data, folder)
}

/// Names encrypted too: nothing can be listed.
pub fn encrypted_header(name: &str, data: &[u8]) -> RawArchive {
    RawArchive {
        header: HeaderForm::Aes,
        ..encrypted_data(name, data)
    }
}

/// `archive` with its header compressed by bzip2, which 7-Zip never writes but `sevenz-rust2` reads.
pub fn bzip2_header(archive: RawArchive) -> RawArchive {
    RawArchive {
        header: HeaderForm::Bzip2,
        ..archive
    }
}

/// Header compressed by a method emu-rust does not read: nothing can be listed.
pub fn zstd_header(name: &str, data: &[u8]) -> RawArchive {
    RawArchive {
        header: HeaderForm::Zstd,
        ..RawArchive::stored(&[(name, data)])
    }
}

pub fn missing_crc(name: &str, data: &[u8]) -> RawArchive {
    let mut a = RawArchive::stored(&[(name, data)]);
    a.entries[0].crc = None;
    a
}

pub fn wrong_crc(name: &str, data: &[u8]) -> RawArchive {
    let mut a = RawArchive::stored(&[(name, data)]);
    a.entries[0].crc = a.entries[0].crc.map(|c| !c);
    a
}

/// The header declares `declared` bytes for a stream of `data.len()` bytes.
pub fn lying_size(name: &str, data: &[u8], declared: u64) -> RawArchive {
    let mut a = RawArchive::stored(&[(name, data)]);
    a.folders[0].sizes[0] = declared;
    a.entries[0].size = declared;
    a
}

/// One file with these attributes (`ATTR_UNIX_SYMLINK`: `data` is the target).
pub fn with_attributes(name: &str, data: &[u8], attributes: u32) -> RawArchive {
    let mut a = RawArchive::stored(&[(name, data)]);
    a.entries[0].attributes = Some(attributes);
    a
}

/// A readable file `name`, then an anti-item `deleted`.
pub fn anti_item(name: &str, data: &[u8], deleted: &str) -> RawArchive {
    let mut a = RawArchive::stored(&[(name, data)]);
    a.entries.push(Entry::without_data(deleted, Kind::Anti));
    a
}

/// `count` one-byte files with names of exactly `name_len` characters, ending in `.bin`, compressed header.
pub fn many_entries(count: usize, name_len: usize) -> RawArchive {
    let names: Vec<String> = (0..count)
        .map(|i| format!("{i:0width$}.bin", width = name_len - 4))
        .collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    RawArchive {
        header: HeaderForm::Lzma,
        ..RawArchive::stored(&files)
    }
}

/// A small archive (about 35 KiB) whose list of files takes about a second to read.
pub fn slow_header(name: &str, data: &[u8]) -> RawArchive {
    let mut a = RawArchive::stored(&[(name, data)]);
    let mut rng = Rng::new(1);
    let mut noise = Entry::without_data("", Kind::Dir);
    // Anything but NUL and surrogates.
    noise.name = (0..16 * 1024)
        .map(|_| 1 + (rng.next() % 0xD000) as u16)
        .collect();
    a.entries.push(noise);
    a.header = HeaderForm::PpmdChain(3);
    a
}

// ---------------------------------------------------------------------------------------------------------------
// Damaged archives
// ---------------------------------------------------------------------------------------------------------------

pub fn truncated(archive: &[u8], len: usize) -> Vec<u8> {
    archive[..len.min(archive.len())].to_vec()
}

/// `archive` with `bytes` written over it at `offset`. CRCs are left alone: see [`repair_crcs`].
pub fn patched(archive: &[u8], offset: usize, bytes: &[u8]) -> Vec<u8> {
    let mut out = archive.to_vec();
    out[offset..offset + bytes.len()].copy_from_slice(bytes);
    out
}

/// Where the header at the end of the file is, or `None` if the start header points outside the file.
pub fn header_range(archive: &[u8]) -> Option<Range<usize>> {
    let field = |at: usize| -> Option<usize> {
        let bytes = archive.get(at..at + 8)?.try_into().ok()?;
        usize::try_from(u64::from_le_bytes(bytes)).ok()
    };
    let start = PACKED_START.checked_add(field(12)?)?;
    let end = start.checked_add(field(20)?)?;
    (end <= archive.len()).then_some(start..end)
}

/// Recomputes the CRC of the header, then that of the start header, so that a change made to the header reaches
/// the parser. Returns false (nothing changed) if the start header points outside the file.
pub fn repair_crcs(archive: &mut [u8]) -> bool {
    let Some(range) = header_range(archive) else {
        return false;
    };
    let crc = crc32fast::hash(&archive[range]);
    archive[28..32].copy_from_slice(&crc.to_le_bytes());
    let crc = crc32fast::hash(&archive[12..32]);
    archive[8..12].copy_from_slice(&crc.to_le_bytes());
    true
}

/// A damaged copy of a valid `archive`; the same `seed` always gives the same bytes. Nine times out of ten the
/// CRCs and the header position are right again, otherwise the parser would refuse almost everything at once.
pub fn mutated(archive: &[u8], seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let range = header_range(archive).expect("mutate a valid archive");
    if rng.below(10) == 0 {
        let mut out = archive.to_vec();
        damage(&mut out, &mut rng);
        return out;
    }
    let mut packs = archive[PACKED_START..range.start].to_vec();
    let mut header = archive[range].to_vec();
    for _ in 0..1 + rng.below(3) {
        // The header is short and does the most harm: three changes out of four.
        if rng.below(4) == 0 {
            damage(&mut packs, &mut rng);
        } else {
            damage(&mut header, &mut rng);
        }
    }
    assemble(&packs, &header)
}

/// Like [`mutated`], but only the packed streams are damaged (the compressed header among them, if any): almost
/// every copy reaches a decoder.
pub fn mutated_data(archive: &[u8], seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let range = header_range(archive).expect("mutate a valid archive");
    let mut packs = archive[PACKED_START..range.start].to_vec();
    for _ in 0..1 + rng.below(4) {
        damage(&mut packs, &mut rng);
    }
    // Same length, or the declared positions would no longer be those of the streams.
    packs.resize(range.start - PACKED_START, 0);
    assemble(&packs, &archive[range])
}

fn damage(bytes: &mut Vec<u8>, rng: &mut Rng) {
    if bytes.is_empty() {
        return;
    }
    let at = rng.below(bytes.len());
    match rng.below(6) {
        0 => bytes[at] ^= 1 << rng.below(8),
        1 => bytes[at] = rng.next() as u8,
        2 => {
            let end = bytes.len().min(at + 1 + rng.below(8));
            bytes[at..end].fill(0xFF);
        }
        3 => bytes.insert(at, rng.next() as u8),
        4 => {
            bytes.remove(at);
        }
        _ => bytes.truncate(at),
    }
}

/// xorshift64*.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// One small archive of every kind above: starting points for [`mutated`].
pub fn corpus() -> Vec<(String, Vec<u8>)> {
    let data: Vec<u8> = b"synthetic content, no game here. ".repeat(20);
    let d = data.as_slice();
    let mut out = Vec::new();
    for method in Method::ALL {
        for solid in [false, true] {
            let files = [("a/one.bin", d), ("a/two.bin", &d[..100]), ("three.txt", d)];
            let bytes = write(method, solid, &files, &["empty"]);
            out.push((format!("{method:?} solid={solid}"), bytes));
        }
    }
    let mut mixed = RawArchive::stored(&[("a.bin", d), ("b.bin", d)]);
    mixed.entries[1].attributes = Some(0x20);
    mixed
        .entries
        .insert(1, Entry::without_data("dir", Kind::Dir));
    mixed
        .entries
        .push(Entry::without_data("empty.bin", Kind::EmptyFile));
    let special = [
        ("mixed entries", mixed),
        ("dictionary", declared_dictionary("a.bin", d, LZMA2_256_MIB)),
        ("bcj2", bcj2("a.exe").0),
        ("dictionary sum", dictionaries_over_the_sum("a.exe").0),
        ("chained compressors", chained_compressors("a.bin", d)),
        ("short lzma", short_properties("a.bin", d, Method::Lzma)),
        ("short ppmd", short_properties("a.bin", d, Method::Ppmd)),
        ("five coders", many_coders("a.bin", d, 5)),
        ("zstd", zstd_method("a.bin", d)),
        ("encrypted data", encrypted_data("a.bin", d)),
        ("encrypted header", encrypted_header("a.bin", d)),
        ("missing crc", missing_crc("a.bin", d)),
        ("wrong crc", wrong_crc("a.bin", d)),
        ("size too large", lying_size("a.bin", d, 1 << 40)),
        ("size too small", lying_size("a.bin", d, 10)),
        ("parent name", RawArchive::stored(&[("../a.bin", d)])),
        ("symlink", with_attributes("a", b"b", ATTR_UNIX_SYMLINK)),
        ("anti-item", anti_item("a.bin", d, "b.bin")),
        ("compressed header", many_entries(8, 255)),
        ("bzip2 header", bzip2_header(many_entries(8, 255))),
    ];
    out.extend(special.map(|(name, a)| (name.to_string(), a.build())));
    // Compressors behind a plain header, so that mutations reach their properties.
    for method in Method::ALL.into_iter().filter(|m| *m != Method::BcjLzma2) {
        let (coder, packed) = compress(method, d);
        let folder = Folder::chain(vec![coder], packed, d.len() as u64, 1);
        out.push((
            format!("{method:?} plain header"),
            RawArchive::single("a.bin", d, folder).build(),
        ));
    }
    out
}
