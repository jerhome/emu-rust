//! `docs/design/v8.2-langue.md` §6: French left outside the pairs of texts, in the sources and the data of every crate.
//! A text goes in a `Tr`, a `tr!` or a `LocalizedText`, with its two versions.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// What stays on purpose: end of the path, part of the finding, reason.
const EXCEPTIONS: [(&str, &str, &str); 9] = [
    (
        "emu-ui/src/lang.rs",
        "Français",
        "a language is named in itself",
    ),
    (
        "emu-ui/src/ui/language.rs",
        "Langue / Language",
        "found by whoever reads only one of the two",
    ),
    ("emu-assets/src/covers.rs", "\"Et\"", LANGUAGE_CODE),
    ("emu-assets/src/covers.rs", "\"La\"", LANGUAGE_CODE),
    ("emu-ui/src/theme.rs", "\"le\"", ARTICLE),
    ("emu-ui/src/theme.rs", "\"la\"", ARTICLE),
    ("emu-ui/src/theme.rs", "\"les\"", ARTICLE),
    ("emu-ui/src/theme.rs", "\"une\"", ARTICLE),
    (
        "emu-library/src/tidy/exec.rs",
        "switch impossible: a unit is blocked",
        "« impossible » is an English word too",
    ),
];

const ARTICLE: &str = "an article skipped in the title of a game, never shown";

const LANGUAGE_CODE: &str = "a language code of the No-Intro / Redump file names, never shown";

const WORDS: &str = "le la les des une du et est sur pas pour dans avec sans jeu jeux fichier fichiers dossier aucun \
                     aucune impossible retour manette clavier";

#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Mark(char),
}

/// Rust source without its comments, character literals and lifetimes; each token with its line.
fn tokens(source: &str) -> Vec<(usize, Token)> {
    let chars: Vec<char> = source.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let mut out = Vec::new();
    let (mut i, mut line) = (0, 1);
    while i < chars.len() {
        let (start, start_line) = (i, line);
        match chars[i] {
            '/' if at(i + 1) == '/' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '/' if at(i + 1) == '*' => {
                let mut depth = 0;
                while i < chars.len() {
                    match (chars[i], at(i + 1)) {
                        ('/', '*') => (depth, i) = (depth + 1, i + 1),
                        ('*', '/') => (depth, i) = (depth - 1, i + 1),
                        _ => {}
                    }
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            '\'' if at(i + 1) == '\\' => {
                i += 3;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                i += 1;
            }
            '\'' if at(i + 2) == '\'' => i += 3,
            '\'' => i += 1,
            '"' => {
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    i += if chars[i] == '\\' { 2 } else { 1 };
                }
                let end = i.min(chars.len());
                out.push((
                    start_line,
                    Token::Text(chars[start + 1..end].iter().collect()),
                ));
                i += 1;
            }
            c if c.is_alphanumeric() || c == '_' => {
                while at(i).is_alphanumeric() || at(i) == '_' {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let hashes = chars[i..].iter().take_while(|c| **c == '#').count();
                if matches!(word.as_str(), "r" | "br" | "cr") && at(i + hashes) == '"' {
                    let close: Vec<char> = std::iter::once('"')
                        .chain(std::iter::repeat_n('#', hashes))
                        .collect();
                    let first = i + hashes + 1;
                    i = first;
                    while i < chars.len() && !chars[i..].starts_with(&close) {
                        i += 1;
                    }
                    out.push((start_line, Token::Text(chars[first..i].iter().collect())));
                    i += close.len();
                } else {
                    out.push((start_line, Token::Word(word)));
                }
            }
            c => {
                if !c.is_whitespace() {
                    out.push((start_line, Token::Mark(c)));
                }
                i += 1;
            }
        }
        let end = i.min(chars.len());
        line += chars[start..end].iter().filter(|c| **c == '\n').count();
    }
    out
}

/// Placeholders count as a word, « x », whatever they hold; escapes do not count.
fn is_french(text: &str) -> bool {
    let mut plain = String::new();
    let mut depth = 0;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                if depth == 0 {
                    plain.push('x');
                }
                depth += 1;
            }
            '}' => depth -= 1,
            '\\' => {
                chars.next();
                plain.push('\n');
            }
            c if depth <= 0 => plain.extend(c.to_lowercase()),
            _ => {}
        }
    }
    // « F1, ? or Ctrl+H » names a key.
    let plain = plain.replace(", ?", ",");
    // Only accented letters, upper and lower case: a table of characters (file names of an archive).
    let letters = plain.chars().filter(|c| c.is_alphabetic()).count();
    if letters >= 6 && !plain.contains(|c: char| c.is_ascii_alphanumeric() || c.is_whitespace()) {
        return false;
    }
    // « = ?1 » is a parameter of an SQL query.
    let spaced = |mark: char| {
        [' ', '\u{a0}', '\u{202f}'].iter().any(|space| {
            plain
                .split(&format!("{space}{mark}"))
                .skip(1)
                .any(|after| mark != '?' || !after.starts_with(|c: char| c.is_ascii_digit()))
        })
    };
    plain.chars().any(|c| "àâäçéèêëîïôöùûüÿœæ«»".contains(c))
        || [':', ';', '?', '!'].into_iter().any(spaced)
        || plain
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| WORDS.split_whitespace().any(|w| w == word))
}

/// What a file is allowed to write.
#[derive(Clone, Copy, Default)]
struct Rules {
    /// `Lang::Fr`, `Lang::En` and `Lang::default()`.
    names_languages: bool,
    /// The fields of a `LocalizedText`.
    reads_pairs: bool,
    /// `pub const X: &str`.
    constants: bool,
}

/// Is argument `n` of `callee` the French half of a pair?
fn is_french_half(callee: &str, n: usize) -> bool {
    match callee.rsplit("::").next().unwrap_or_default() {
        "tr!" => n == 1,
        "new" => n == 0 && (callee.ends_with("Tr::new") || callee.ends_with("LocalizedText::new")),
        _ => false,
    }
}

/// End of the item that starts at `i`, attributes included.
fn item_end(tokens: &[(usize, Token)], mut i: usize) -> usize {
    let mut open = Vec::new();
    while let Some((_, token)) = tokens.get(i) {
        i += 1;
        match token {
            Token::Mark(c @ ('(' | '[' | '{')) => open.push(*c),
            Token::Mark(')' | ']') => {
                open.pop();
            }
            Token::Mark('}') if open.pop().is_none() || open.is_empty() => return i,
            Token::Mark(';') if open.is_empty() => return i,
            _ => {}
        }
    }
    i
}

/// Findings of a Rust source, and the modules in a file of their own that only the tests have.
fn scan_rust(source: &str, rules: Rules) -> (Vec<(usize, String)>, BTreeSet<String>) {
    let tokens = tokens(source);
    let word = |i: usize| match tokens.get(i) {
        Some((_, Token::Word(w))) => w.as_str(),
        _ => "",
    };
    let mark = |i: usize| match tokens.get(i) {
        Some((_, Token::Mark(c))) => *c,
        _ => '\0',
    };
    let (mut found, mut test_modules) = (Vec::new(), BTreeSet::new());
    // What is called at each open bracket, and the argument being read.
    let mut calls: Vec<(String, usize)> = Vec::new();
    let mut path = String::new();
    let mut i = 0;
    while let Some((line, token)) = tokens.get(i) {
        let test_only = mark(i) == '#'
            && mark(i + 1) == '['
            && (word(i + 2) == "test"
                || word(i + 2) == "cfg"
                    && (word(i + 4) == "test" && mark(i + 5) == ')'
                        || word(i + 4) == "all" && word(i + 6) == "test"));
        if test_only {
            let end = item_end(&tokens, i);
            if let Some(n) = (i..end).find(|n| word(*n) == "mod")
                && mark(n + 2) == ';'
            {
                test_modules.insert(word(n + 1).to_owned());
            }
            i = end;
            path.clear();
            continue;
        }
        match token {
            Token::Word(w) => {
                if !path.ends_with("::") {
                    path.clear();
                }
                path.push_str(w);
                if !rules.names_languages
                    && ["Lang::Fr", "Lang::En", "Lang::default"]
                        .iter()
                        .any(|named| path.ends_with(named))
                {
                    found.push((*line, path.clone()));
                }
                if !rules.reads_pairs && w == "fr" && i > 0 && mark(i - 1) == '.' {
                    found.push((*line, ".fr".to_owned()));
                }
                let public = i > 0 && (word(i - 1) == "pub" || mark(i - 1) == ')');
                if !rules.constants
                    && w == "const"
                    && public
                    && mark(i + 2) == ':'
                    && mark(i + 3) == '&'
                    && word(i + 4) == "str"
                {
                    found.push((*line, format!("const {}: &str", word(i + 1))));
                }
            }
            Token::Text(text) => {
                let half = calls
                    .last()
                    .is_some_and(|(callee, n)| is_french_half(callee, *n));
                if !half && is_french(text) {
                    found.push((*line, format!("{text:?}")));
                }
                path.clear();
            }
            Token::Mark(c) => match c {
                '(' | '[' | '{' => calls.push((std::mem::take(&mut path), 0)),
                ':' | '!' => path.push(*c),
                _ => {
                    path.clear();
                    match c {
                        ')' | ']' | '}' => {
                            calls.pop();
                        }
                        ',' => {
                            if let Some((_, n)) = calls.last_mut() {
                                *n += 1;
                            }
                        }
                        _ => {}
                    }
                }
            },
        }
        i += 1;
    }
    (found, test_modules)
}

/// Values of a data file, except those of a key named `fr`; a text of one letter is the name of a key.
fn scan_toml(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut key = String::new();
    for (n, line) in source.lines().enumerate() {
        let mut word = String::new();
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '#' => break,
                '"' | '\'' => {
                    let mut text = String::new();
                    while let Some(t) = chars.next().filter(|t| *t != c) {
                        text.push(t);
                        if t == '\\' && c == '"' {
                            text.extend(chars.next());
                        }
                    }
                    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
                    // A quoted key is followed by its value.
                    if chars.as_str().trim_start().starts_with('=') {
                        word = text;
                    } else if key != "fr" && letters >= 2 && is_french(&text) {
                        found.push((n + 1, format!("{key} = {text:?}")));
                    }
                }
                '=' => key = std::mem::take(&mut word),
                c if c.is_alphanumeric() || c == '_' || c == '-' => word.push(c),
                ' ' => {}
                _ => word.clear(),
            }
        }
    }
    found
}

fn files(dir: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for path in entries.map(|e| e.unwrap().path()) {
        if path.is_dir() {
            files(&path, extension, out);
        } else if path.extension().is_some_and(|e| e == extension) {
            out.push(path);
        }
    }
}

/// `emu-ui/src/ui/text.rs` on every system.
fn shown(path: &Path, crates: &Path) -> String {
    let parts: Vec<_> = path
        .strip_prefix(crates)
        .unwrap()
        .iter()
        .map(|p| p.to_string_lossy())
        .collect();
    parts.join("/")
}

#[test]
fn no_french_left() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for krate in fs::read_dir(&crates).unwrap().map(|e| e.unwrap().path()) {
        let mut sources = Vec::new();
        files(&krate.join("src"), "rs", &mut sources);
        let scanned: Vec<_> = sources
            .into_iter()
            .map(|path| {
                let name = shown(&path, &crates);
                let rules = Rules {
                    names_languages: name == "emu-ui/src/lang.rs",
                    reads_pairs: name.starts_with("emu-assets/") || name == "emu-ui/src/lang.rs",
                    constants: !(name.starts_with("emu-ui/") && name.ends_with("text.rs")),
                };
                let (findings, tests) = scan_rust(&fs::read_to_string(&path).unwrap(), rules);
                (path, name, findings, tests)
            })
            .collect();
        // Where the files of the test modules are: next to `mod.rs` and `lib.rs`, else in the folder of the module.
        let mut test_files: Vec<PathBuf> = Vec::new();
        for (path, _, _, tests) in &scanned {
            let stem = path.file_stem().unwrap();
            let folder = if ["mod", "lib", "main"].iter().any(|s| stem == *s) {
                path.parent().unwrap().to_owned()
            } else {
                path.with_extension("")
            };
            test_files.extend(tests.iter().map(|name| folder.join(name)));
        }
        for (path, name, findings, _) in scanned {
            let test = test_files
                .iter()
                .any(|t| path.starts_with(t) || path == t.with_extension("rs"));
            if !test {
                found.extend(
                    findings
                        .into_iter()
                        .map(|(line, what)| (name.clone(), line, what)),
                );
            }
        }
        let mut data = Vec::new();
        files(&krate.join("data"), "toml", &mut data);
        for path in data {
            let findings = scan_toml(&fs::read_to_string(&path).unwrap());
            let name = shown(&path, &crates);
            found.extend(
                findings
                    .into_iter()
                    .map(|(line, what)| (name.clone(), line, what)),
            );
        }
    }
    found.retain(|(name, _, what)| {
        !EXCEPTIONS
            .iter()
            .any(|(end, part, _)| name.ends_with(end) && what.contains(part))
    });
    found.sort();
    let list: String = found
        .iter()
        .map(|(name, line, what)| format!("crates/{name}:{line}: {what}\n"))
        .collect();
    assert!(found.is_empty(), "{} left\n{list}", found.len());
}

#[test]
fn the_scanner_finds_french_outside_the_pairs() {
    let source = r##"
// Un commentaire à ignorer
/* « lui /* aussi */ » */
pub const BACK: Tr = Tr::new("Précédent", "Back");
pub const OLD: &str = "Fermer";
fn shown<'a>(l: Lang, n: u32) -> String {
    let c = 'é';
    tr!(l, "{n} jeux trouvés", "{n} games found")
}
fn left(l: Lang) {
    log("Dossier absent");
    warn(r#"Erreur : "x""#);
    tr!(l, "un", "Le jeu", quoi("où"));
    let _ = (Lang::Fr, name.fr, "Loading: {échec}", "a\
        b", "Scan", Lang::default());
    sql("SELECT path FROM game WHERE id = ?1", "Quitter ?", "ÀÈÌÒÙàèìòù");
}
#[error("lecture impossible")]
struct Unreadable;
#[cfg(test)]
mod fixtures;
#[cfg(any(test, unix))]
fn kept() { say("Aucun core") }
#[cfg(all(test, unix))]
mod tests {
    fn f() { say("Aucun jeu"); }
}
fn placeholders() {
    say("from {} to {}; {name}: {e}");
    say("{name} : {e}");
}
"##;
    let (found, tests) = scan_rust(source, Rules::default());
    let found: Vec<_> = found.iter().map(|(l, w)| (*l, w.as_str())).collect();
    assert_eq!(
        found,
        [
            (5, "const OLD: &str"),
            (11, r#""Dossier absent""#),
            (12, r#""Erreur : \"x\"""#),
            (13, r#""Le jeu""#),
            (13, r#""où""#),
            (14, "Lang::Fr"),
            (14, ".fr"),
            (15, "Lang::default"),
            (16, r#""Quitter ?""#),
            (18, r#""lecture impossible""#),
            (23, r#""Aucun core""#),
            (30, r#""{name} : {e}""#),
        ]
    );
    assert_eq!(tests, BTreeSet::from(["fixtures".to_owned()]));
}

#[test]
fn the_scanner_finds_french_in_the_data() {
    let source = r#"
# Un commentaire à ignorer
name = { fr = "Clavier français", en = "French keyboard" }
note = "Le core lit déjà les .zip"
key = "é"
list = [
  "Game", "Jeu absent", # à ignorer
]
"é" = "a"
"#;
    let found: Vec<_> = scan_toml(source).into_iter().map(|(l, _)| l).collect();
    assert_eq!(found, [4, 7]);
}
