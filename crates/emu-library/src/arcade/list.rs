//! Reader of the arcade lists of libretro-database. The file is untrusted: every bound below is checked while reading,
//! an entity is only ever a predefined or numeric one, and nothing recurses.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion, escape};

use crate::LibraryError;
use crate::archive::open_regular;
use crate::custom::is_unsafe_text_char;

const MAX_SIZE: u64 = 64 * 1024 * 1024;
const MAX_DEPTH: usize = 8;
const MAX_GAMES: usize = 50_000;
const MAX_FILES: usize = 1_000_000;
const MAX_FILES_PER_GAME: usize = 2_000;
const MAX_GAME_NAME: usize = 32;
/// Title of a game, name of a file.
const MAX_TEXT: usize = 256;

/// The games one core knows. Their files are bounded but not kept.
#[derive(Debug)]
pub struct ArcadeList {
    /// By name in lower case.
    games: HashMap<Box<str>, Entry>,
}

#[derive(Debug)]
struct Entry {
    title: Box<str>,
    bios: bool,
}

impl ArcadeList {
    /// A game out of bounds is left out; a file out of bounds, malformed or without any game is refused.
    pub fn load(path: &Path) -> Result<Self, LibraryError> {
        let io = |source| LibraryError::Io {
            path: path.to_path_buf(),
            source,
        };
        let refused = |message: &str| LibraryError::ArcadeList {
            path: path.to_path_buf(),
            message: message.to_owned(),
        };
        let mut bytes = Vec::new();
        open_regular(path)
            .map_err(io)?
            .take(MAX_SIZE + 1)
            .read_to_end(&mut bytes)
            .map_err(io)?;
        if bytes.len() as u64 > MAX_SIZE {
            return Err(LibraryError::TooLarge {
                path: path.to_path_buf(),
            });
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| refused("text is not UTF-8"))?;
        let games = read(text).map_err(refused)?;
        if games.is_empty() {
            return Err(refused("no game in the list"));
        }
        Ok(ArcadeList { games })
    }

    /// BIOS included.
    pub fn len(&self) -> usize {
        self.games.len()
    }

    pub fn is_empty(&self) -> bool {
        self.games.is_empty()
    }

    /// `name`: file stem of the archive, in lower case.
    pub fn title(&self, name: &str) -> Option<&str> {
        self.games.get(name).map(|g| &*g.title)
    }

    pub fn is_bios(&self, name: &str) -> bool {
        self.games.get(name).is_some_and(|g| g.bios)
    }
}

/// Why the whole file is refused: never a quote of its content.
type Refusal = &'static str;

const MALFORMED: Refusal = "malformed XML";

fn read(text: &str) -> Result<HashMap<Box<str>, Entry>, Refusal> {
    let mut reader = Reader::from_str(text);
    let mut parser = Parser::default();
    loop {
        match reader.read_event().map_err(|_| MALFORMED)? {
            Event::Start(tag) => parser.open(&tag)?,
            Event::Empty(tag) => {
                parser.open(&tag)?;
                parser.close();
            }
            Event::End(_) => parser.close(),
            Event::Text(t) if parser.in_title => parser.text(&t.decode().map_err(|_| MALFORMED)?),
            Event::CData(t) if parser.in_title => parser.text(&t.decode().map_err(|_| MALFORMED)?),
            Event::GeneralRef(r) if parser.in_title => {
                let c = character(&r)?;
                parser.text(c.encode_utf8(&mut [0; 4]));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    // A cut file ends without an error of the reader.
    if parser.depth != 0 {
        return Err(MALFORMED);
    }
    Ok(parser.games)
}

/// The character of `&lt;` or `&#60;`; any other entity is undefined here, the DOCTYPE being ignored.
fn character(reference: &BytesRef<'_>) -> Result<char, Refusal> {
    if let Some(c) = reference.resolve_char_ref().map_err(|_| MALFORMED)? {
        return Ok(c);
    }
    let name = reference.decode().map_err(|_| MALFORMED)?;
    escape::resolve_xml_entity(&name)
        .and_then(|s| s.chars().next())
        .ok_or(MALFORMED)
}

#[derive(Default)]
struct Parser {
    games: HashMap<Box<str>, Entry>,
    depth: usize,
    seen_games: usize,
    seen_files: usize,
    /// The `<game>` being read.
    game: Option<Game>,
    /// In the `<description>` of `game`, not deeper.
    in_title: bool,
}

#[derive(Default)]
struct Game {
    name: Option<String>,
    title: String,
    bios: bool,
    files: usize,
    out_of_bounds: bool,
}

impl Parser {
    fn open(&mut self, tag: &BytesStart<'_>) -> Result<(), Refusal> {
        self.depth += 1;
        self.in_title = false;
        if self.depth > MAX_DEPTH {
            return Err("nested too deeply");
        }
        match (self.depth, tag.name().as_ref()) {
            (2, b"game") => {
                self.seen_games += 1;
                if self.seen_games > MAX_GAMES {
                    return Err("too many games");
                }
                self.game = Some(Game::of(tag)?);
            }
            (3, b"description") => {
                self.in_title = self.game.as_ref().is_some_and(|g| g.title.is_empty());
            }
            (3, b"rom") => {
                self.seen_files += 1;
                if self.seen_files > MAX_FILES {
                    return Err("too many files");
                }
                if let Some(game) = &mut self.game {
                    game.files += 1;
                    let named = attribute(tag, b"name")?.is_some_and(|name| is_text(&name));
                    game.out_of_bounds |= !named || game.files > MAX_FILES_PER_GAME;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn close(&mut self) {
        self.in_title = false;
        if self.depth == 2
            && let Some(game) = self.game.take()
            && let Some((name, entry)) = game.entry()
        {
            self.games.entry(name).or_insert(entry);
        }
        self.depth = self.depth.saturating_sub(1);
    }

    fn text(&mut self, text: &str) {
        if let Some(game) = &mut self.game {
            // One piece past the bound is enough to refuse the title.
            if game.title.len() <= MAX_TEXT {
                game.title.push_str(text);
            }
        }
    }
}

impl Game {
    fn of(tag: &BytesStart<'_>) -> Result<Self, Refusal> {
        let is = |name: &[u8], value: &str| Ok(attribute(tag, name)?.as_deref() == Some(value));
        Ok(Game {
            name: attribute(tag, b"name")?.filter(|n| is_game_name(n)),
            bios: is(b"isbios", "yes")? || is(b"runnable", "no")?,
            ..Game::default()
        })
    }

    /// `None`: out of bounds. A game without a title is named after its archive.
    fn entry(self) -> Option<(Box<str>, Entry)> {
        let name = self.name.filter(|_| !self.out_of_bounds)?;
        let title = match self.title.trim() {
            "" => name.as_str(),
            title if is_text(title) => title,
            _ => return None,
        };
        Some((
            name.to_ascii_lowercase().into(),
            Entry {
                title: title.into(),
                bios: self.bios,
            },
        ))
    }
}

fn attribute(tag: &BytesStart<'_>, name: &[u8]) -> Result<Option<String>, Refusal> {
    // Without the check of duplicates, which is quadratic: a hostile tag may hold a million attributes.
    for a in tag.attributes().with_checks(false) {
        let a = a.map_err(|_| MALFORMED)?;
        if a.key.as_ref() == name {
            return a
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, tag.decoder())
                .map(|v| Some(v.into_owned()))
                .map_err(|_| MALFORMED);
        }
    }
    Ok(None)
}

/// `[A-Za-z0-9_-]{1,32}`.
fn is_game_name(name: &str) -> bool {
    (1..=MAX_GAME_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_text(text: &str) -> bool {
    (1..=MAX_TEXT).contains(&text.len()) && !text.chars().any(is_unsafe_text_char)
}
