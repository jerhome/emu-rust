//! The synthetic definitions of `tests/tools/mkcustom.py` loaded by `Catalog::load`: every case
//! of its manifest gives the expected systems and errors. Public API only; no test publishes a catalog.
//!
//! Three expectations of the manifest are corrected here, each one with the reason (design 8.0, ADR 0025):
//! - `e-reserved-table-id` (id `psx`, another database): an id of an **official** system is a conflict of the catalog
//!   (`SwitchKind::Uncertain`, ADR 0025 §10), exactly like `conflict-same-id` (id `megadrive`); only the ids of the
//!   table that no official system uses stay reserved to their own database (case added below with `pcengine`);
//! - `e-forbidden-extension-bin`: `bin` is in the 8.0 disc list but is kept for cartridges (Atari 2600, ADR 0025
//!   §9): `cartridge_extensions` decides per core, the definition may hold it;
//! - the case names themselves are kept.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use emu_library::{
    Catalog, CustomSystemDraft, DatSource, DefinitionError, DefinitionOrigin, LibraryError,
    SwitchKind, SystemKind, custom_text, parse_bounded_toml, parse_custom, validate_custom,
    write_custom,
};
use serde_json::Value;

/// Generated once per test binary (the only subprocess). python3 is required: the tests are ignored on Windows
/// (`cfg_attr`), where it is not part of the runners, and fail loudly elsewhere rather than pass without checking.
fn data() -> &'static (PathBuf, Value) {
    static DATA: OnceLock<(PathBuf, Value)> = OnceLock::new();
    DATA.get_or_init(|| {
        let python = Command::new("python3")
            .args(["-I", "-c", "pass"])
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(python, "python3 is required by these tests");
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
        fs::create_dir_all(base).unwrap();
        let old = std::time::Duration::from_secs(3600);
        for e in fs::read_dir(base).unwrap().flatten() {
            let stale = e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > old));
            if stale && e.file_name().to_string_lossy().starts_with("mkcustom-") {
                let _ = fs::remove_dir_all(e.path());
            }
        }
        let root = base.join(format!("mkcustom-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let out = root.join("gen");
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("tools")
            .join("mkcustom.py");
        let status = Command::new("python3")
            .arg("-I")
            .arg(script)
            .arg(&out)
            .status()
            .expect("python3 runs");
        assert!(status.success(), "mkcustom.py failed");
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(out.join("manifest.json")).unwrap()).unwrap();
        (out, manifest)
    })
}

fn variant(error: &DefinitionError) -> String {
    let text = format!("{error:?}");
    text.split(['(', ' ']).next().unwrap().to_owned()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

#[test]
#[cfg_attr(windows, ignore = "needs python3")]
fn every_definition_case_of_the_manifest_loads_as_expected() {
    let (root, manifest) = data();
    let cases = manifest["definitions"].as_array().unwrap();
    assert!(cases.len() >= 70, "{} cases", cases.len());
    let mut seen = 0;
    for case in cases {
        let name = case["case"].as_str().unwrap();
        if case["api_only"].as_bool() == Some(true) {
            continue;
        }
        let dir = root.join(case["dir"].as_str().unwrap());
        let loaded = Catalog::load(&dir);
        let mut ok = strings(&case["expect"]["ok"]);
        let mut errors: BTreeMap<String, String> = case["expect"]["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["id"].as_str().unwrap().to_owned(),
                    e["error"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        // Corrections explained at the top of this file.
        if name == "e-reserved-table-id" {
            ok = vec!["psx".into()];
            errors.clear();
        }
        if name == "e-forbidden-extension-bin" {
            ok = vec!["fe".into()];
            errors.clear();
        }
        let mut got_ok: Vec<String> = loaded.catalog.customs().map(|c| c.id.clone()).collect();
        got_ok.sort();
        ok.sort();
        assert_eq!(got_ok, ok, "{name}: loaded systems");
        let got_errors: BTreeMap<String, String> = loaded
            .problems
            .iter()
            .map(|p| (p.id.clone(), variant(&p.error)))
            .collect();
        assert_eq!(got_errors, errors, "{name}: errors");
        assert_eq!(
            loaded.problems.len(),
            errors.len(),
            "{name}: one problem per file"
        );
        for p in &loaded.problems {
            assert!(p.file.starts_with(&dir), "{name}: {:?}", p.file);
        }
        seen += 1;
    }
    assert!(seen >= 70, "{seen} cases checked");
}

#[test]
#[cfg_attr(windows, ignore = "needs python3")]
fn a_newer_format_keeps_the_file_intact_and_a_pcengine_with_another_database_is_reserved() {
    let (root, _) = data();
    let dir = root.join("definitions").join("e-newer-format");
    let before = fs::read(dir.join("fmt3.toml")).unwrap();
    let loaded = Catalog::load(&dir);
    assert_eq!(loaded.problems[0].error, DefinitionError::NewerFormat(5));
    assert_eq!(fs::read(dir.join("fmt3.toml")).unwrap(), before);

    // A table id that no official system uses is reserved to its own database.
    let tmp = tempfile::tempdir().unwrap();
    let text = fs::read_to_string(
        root.join("definitions")
            .join("valid-pcengine")
            .join("pcengine.toml"),
    )
    .unwrap();
    fs::write(
        tmp.path().join("pcengine.toml"),
        text.replace("NEC - PC Engine - TurboGrafx 16", "Demo - Not A PC Engine"),
    )
    .unwrap();
    let loaded = Catalog::load(tmp.path());
    assert_eq!(loaded.problems.len(), 1);
    assert_eq!(loaded.problems[0].error, DefinitionError::ReservedId);
    // With its own database it loads.
    fs::write(tmp.path().join("pcengine.toml"), text).unwrap();
    assert!(
        Catalog::load(tmp.path())
            .catalog
            .custom("pcengine")
            .is_some()
    );
}

#[test]
#[cfg_attr(windows, ignore = "needs python3")]
fn conflict_cases_give_the_documented_switch_kinds() {
    let (root, _) = data();
    let kind = |case: &str, custom: &str| -> (SwitchKind, Vec<String>, Vec<String>) {
        let loaded = Catalog::load(&root.join("definitions").join(case));
        let p = loaded
            .pending_switches
            .iter()
            .find(|p| p.custom_id == custom)
            .unwrap_or_else(|| panic!("{case}: no proposal for {custom}"));
        (
            p.kind,
            loaded
                .catalog
                .masked_official()
                .iter()
                .map(|s| s.id.clone())
                .collect(),
            loaded.catalog.reserved_folders().to_vec(),
        )
    };
    assert_eq!(
        kind("conflict-same-id", "megadrive"),
        (
            SwitchKind::Uncertain,
            vec!["megadrive".to_owned()],
            Vec::new()
        )
    );
    assert_eq!(
        kind("conflict-same-database", "mymd"),
        (
            SwitchKind::NeedsMove,
            vec!["megadrive".to_owned()],
            vec!["megadrive".to_owned()]
        )
    );
    assert_eq!(
        kind("conflict-both", "megadrive"),
        (
            SwitchKind::InPlace,
            vec!["megadrive".to_owned()],
            Vec::new()
        )
    );
    // No database but the id of an official system: an uncertain conflict, as the manifest suggests.
    assert_eq!(
        kind("conflict-no-database-official-id", "nes"),
        (SwitchKind::Uncertain, vec!["nes".to_owned()], Vec::new())
    );
    // The same cases without a conflict give no proposal.
    let loaded = Catalog::load(&root.join("definitions").join("valid-minimal"));
    assert!(loaded.pending_switches.is_empty() && loaded.catalog.masked_official().is_empty());
}

#[test]
#[cfg_attr(windows, ignore = "needs python3")]
fn the_trees_of_the_manifest_give_the_documented_reserved_folders() {
    let (root, manifest) = data();
    let trees = manifest["trees"].as_array().unwrap();
    let load = |case: &str| {
        let t = trees
            .iter()
            .find(|t| t["case"] == case)
            .unwrap_or_else(|| panic!("{case}"));
        Catalog::load(&root.join(t["dir"].as_str().unwrap()).join("systems"))
    };
    // gone (retired), broken (in error); roms/orphan is the tidy's business (an id of the database).
    assert_eq!(
        load("reserved-folders").catalog.reserved_folders(),
        ["broken", "gone"]
    );
    // megadrive is an active official id: an invalid file or a replaced one never reserves it.
    let active = load("active-id-never-reserved");
    assert_eq!(active.problems.len(), 1);
    assert!(active.catalog.reserved_folders().is_empty());
    assert!(
        active
            .catalog
            .system("megadrive")
            .is_some_and(|s| !s.is_custom())
    );
    // An uncertain conflict keeps the id of the custom system active.
    let uncertain = load("conflict-uncertain-rows");
    assert!(uncertain.catalog.reserved_folders().is_empty());
    assert_eq!(uncertain.pending_switches[0].kind, SwitchKind::Uncertain);
    // The retired names: only the exact ones are accepted.
    let listed = emu_library::retired_customs(
        &root
            .join(
                trees.iter().find(|t| t["case"] == "retired-names").unwrap()["dir"]
                    .as_str()
                    .unwrap(),
            )
            .join("systems"),
    );
    let names: Vec<String> = listed
        .iter()
        .map(|r| r.file.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        ["zzdemo-1700000000.toml", "zzdemo-1700000002.replaced.toml"]
    );
}

// ---- a definition as text, without its file (design v8.4 §7) ----

const CARTRIDGES: &str = r#"format = 1
render = "software"

[system]
id = "zzdemo"
name = "Demo System"
database = "Demo - Fictional - Console"
extensions = ["dmo", "bin"]
dat = ["no-intro"]
screenscraper = 9001
igdb = 9002

[cores]
list = ["demo_core"]
ignored_firmware = ["demo/bios.bin"]

[origin]
core = "demo_core"
info_name = "Demo (Fictional Core)"
created_by = "8.3.0"
created_unix = 1764028800
"#;

const CDS: &str = r#"format = 2
render = "software"

[system]
id = "zzdisc"
name = "PC Engine CD"
extensions = ["cue", "chd"]
dat = ["redump"]

[cores]
list = ["demo_core", "other_core"]
ignored_firmware = []

[origin]
core = "demo_core"
created_by = "8.4.0"
created_unix = 1764028800
"#;

/// What a machine of format 4 is for good: 8.6 writes it, every later version reads it.
const COMPUTER: &str = r#"format = 4
render = "software"

[system]
id = "zzmicro"
name = "Demo Computer"
database = "Demo - Fictional - Computer"
extensions = ["tap", "dsk", "img", "bin"]
dat = ["tosec"]

[cores]
list = ["demo_core"]
ignored_firmware = []

[origin]
core = "demo_core"
created_by = "8.6.0"
created_unix = 1764028800
"#;

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn cartridges() -> CustomSystemDraft {
    CustomSystemDraft {
        id: "zzdemo".into(),
        name: "Demo System".into(),
        database: Some("Demo - Fictional - Console".into()),
        extensions: owned(&["dmo", "bin"]),
        dats: vec![DatSource::NoIntro],
        screenscraper: Some(9001),
        igdb: Some(9002),
        cores: owned(&["demo_core"]),
        ignored_firmware: owned(&["demo/bios.bin"]),
        computer: false,
        origin: DefinitionOrigin {
            core: "demo_core".into(),
            info_name: Some("Demo (Fictional Core)".into()),
            created_by: "8.3.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

fn cds() -> CustomSystemDraft {
    CustomSystemDraft {
        id: "zzdisc".into(),
        name: "PC Engine CD".into(),
        database: None,
        extensions: owned(&["cue", "chd"]),
        dats: vec![DatSource::Redump],
        screenscraper: None,
        igdb: None,
        cores: owned(&["demo_core", "other_core"]),
        ignored_firmware: Vec::new(),
        computer: false,
        origin: DefinitionOrigin {
            core: "demo_core".into(),
            info_name: None,
            created_by: "8.4.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

fn computer() -> CustomSystemDraft {
    CustomSystemDraft {
        id: "zzmicro".into(),
        name: "Demo Computer".into(),
        database: Some("Demo - Fictional - Computer".into()),
        extensions: owned(&["tap", "dsk", "img", "bin"]),
        dats: vec![DatSource::Tosec],
        screenscraper: None,
        igdb: None,
        cores: owned(&["demo_core"]),
        ignored_firmware: Vec::new(),
        computer: true,
        origin: DefinitionOrigin {
            core: "demo_core".into(),
            info_name: None,
            created_by: "8.6.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

/// The playlists of a computer are known in memory, never written: an edit gives the same file.
#[test]
fn a_computer_takes_its_playlists_in_its_folder_without_writing_it() {
    let dir = tempfile::tempdir().unwrap();
    write_custom(dir.path(), &computer(), &Catalog::official()).unwrap();
    let catalog = Catalog::load(dir.path()).catalog;
    let system = catalog.system("zzmicro").unwrap();
    assert_eq!(system.kind, SystemKind::Computer);
    assert_eq!(system.extensions, ["tap", "dsk", "img", "bin", "m3u"]);
    assert_eq!(system.folder_extensions, system.extensions);
    let draft = CustomSystemDraft::from_custom(&catalog, "zzmicro").unwrap();
    assert_eq!(draft, computer());
    let file = write_custom(dir.path(), &draft, &catalog).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), COMPUTER);
}

#[test]
fn the_text_of_a_machine_is_the_file_written_for_it() {
    for (draft, text) in [
        (cartridges(), CARTRIDGES),
        (cds(), CDS),
        (computer(), COMPUTER),
    ] {
        assert_eq!(custom_text(&draft).unwrap(), text);
        let dir = tempfile::tempdir().unwrap();
        let file = write_custom(dir.path(), &draft, &Catalog::official()).unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), text);
    }
}

#[test]
fn the_text_of_a_machine_gives_the_machine_back() {
    for (draft, text) in [
        (cartridges(), CARTRIDGES),
        (cds(), CDS),
        (computer(), COMPUTER),
    ] {
        assert_eq!(parse_custom(text).unwrap(), draft);
        // As saved by an editor of Windows.
        assert_eq!(parse_custom(&text.replace('\n', "\r\n")).unwrap(), draft);
    }
}

/// What the text shows to the user is cleaned, by the writer as by the reader.
#[test]
fn control_and_bidirectional_characters_never_go_through() {
    let mut draft = cartridges();
    draft.origin.created_by = "8.3\u{202E}.0\u{7}".into();
    assert_eq!(custom_text(&draft).unwrap(), CARTRIDGES);
    let hostile = CARTRIDGES.replace("8.3.0", "8.3\\u202E.0\\u0007");
    assert_eq!(parse_custom(&hostile).unwrap(), cartridges());
}

/// Each refusal is the one of the same text as a file of `systems/`.
#[test]
fn a_text_is_refused_like_the_file_of_a_definition() {
    use DefinitionError as E;
    let v1 = |from: &str, to: &str| {
        assert!(CARTRIDGES.contains(from), "{from}");
        CARTRIDGES.replacen(from, to, 1)
    };
    let v2 = |from: &str, to: &str| {
        assert!(CDS.contains(from), "{from}");
        CDS.replacen(from, to, 1)
    };
    let v4 = |from: &str, to: &str| {
        assert!(COMPUTER.contains(from), "{from}");
        COMPUTER.replacen(from, to, 1)
    };
    let forbidden = |ext: &str| E::ForbiddenExtension(ext.into());
    let nine = "[\"a\", \"b\", \"c\", \"d\", \"e\", \"f\", \"g\", \"h\", \"i\"]";
    let cases = [
        ("zzdemo", v1("format = 1", "format = 5"), E::NewerFormat(5)),
        (
            "zzdisc",
            v2("format = 2", "format = 4"),
            E::ForbiddenExtension("cue".into()),
        ),
        ("zzmicro", v4("\"img\"", "\"zip\""), forbidden("zip")),
        ("zzmicro", v4("\"img\"", "\"m3u\""), forbidden("m3u")),
        ("zzmicro", v4("\"img\"", "\"chd\""), forbidden("chd")),
        ("zzmicro", v4("\"img\"", "\"iso\""), forbidden("iso")),
        // Files that list the paths of disks.
        ("zzmicro", v4("\"img\"", "\"cmd\""), forbidden("cmd")),
        ("zzmicro", v4("\"img\"", "\"vfl\""), forbidden("vfl")),
        // As cartridges, `img` is an image of a CD.
        ("zzmicro", v4("format = 4", "format = 1"), forbidden("img")),
        (
            "zzmicro",
            v4("dat = [\"tosec\"]", "dat = [\"redump\"]"),
            E::UnsupportedDat("redump".into()),
        ),
        (
            "zzdemo",
            v1("software", "hardware"),
            E::UnsupportedRender("hardware".into()),
        ),
        (
            "zzdemo",
            v1("format = 1", "format = 2"),
            E::ForbiddenExtension("dmo".into()),
        ),
        (
            "zzdisc",
            v2("format = 2", "format = 1"),
            E::ForbiddenExtension("cue".into()),
        ),
        (
            "zzdisc",
            v2("\"chd\"", "\"dmo\""),
            E::ForbiddenExtension("dmo".into()),
        ),
        (
            "zzdemo",
            v1("\"bin\"", "\"zip\""),
            E::ForbiddenExtension("zip".into()),
        ),
        ("zzdemo", v1("[\"dmo\", \"bin\"]", "[]"), E::NoExtension),
        (
            "zzdisc",
            v2("redump", "no-intro"),
            E::UnsupportedDat("no-intro".into()),
        ),
        (
            "zzdemo",
            v1("no-intro", "redump"),
            E::UnsupportedDat("redump".into()),
        ),
        (
            "zzdemo",
            v1("no-intro", "nowhere"),
            E::UnsupportedDat("nowhere".into()),
        ),
        ("ZZ", v1("zzdemo", "ZZ"), E::InvalidId),
        ("pcengine", v1("zzdemo", "pcengine"), E::ReservedId),
        ("zzdemo", v1("Demo System", ""), E::InvalidName),
        ("zzdemo", v1("Demo System", "a\\u202Eb"), E::InvalidName),
        (
            "zzdemo",
            v1("Demo - Fictional - Console", "../x"),
            E::InvalidDatabase,
        ),
        (
            "zzdemo",
            v1("list = [\"demo_core\"]", "list = []"),
            E::NoCore,
        ),
        ("zzdemo", v1("[\"demo_core\"]", nine), E::TooManyCores),
        (
            "zzdemo",
            v1("[\"demo_core\"]", "[\"../x\"]"),
            E::InvalidCore("../x".into()),
        ),
        (
            "zzdemo",
            v1("core = \"demo_core\"", "core = \"../x\""),
            E::InvalidOrigin,
        ),
        (
            "zzdemo",
            v1("demo/bios.bin", "../bios.bin"),
            E::UnsafeFirmwarePath("../bios.bin".into()),
        ),
    ];
    for (id, text, error) in cases {
        assert_eq!(parse_custom(&text), Err(error.clone()), "{text}");
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(format!("{id}.toml")), &text).unwrap();
        let loaded = Catalog::load(dir.path());
        assert_eq!(loaded.problems.len(), 1, "{text}");
        assert_eq!(loaded.problems[0].error, error, "as a file: {text}");
    }
}

#[test]
fn a_hostile_text_is_refused_without_a_panic() {
    // The bound is that of a file: 64 KiB, the last byte included.
    let padded = |len: usize| format!("{CARTRIDGES}{}", "#".repeat(len - CARTRIDGES.len()));
    assert_eq!(parse_custom(&padded(65_536)).unwrap(), cartridges());
    assert_eq!(
        parse_custom(&padded(65_537)),
        Err(DefinitionError::TooLarge)
    );

    let deep = 30_000;
    let texts = [
        String::new(),
        "\0".repeat(1000),
        "format".to_owned(),
        "format = 0".to_owned(),
        "format = -1".to_owned(),
        "format = \"1\"".to_owned(),
        "format = 99999999999999999999".to_owned(),
        "format = 1".to_owned(),
        format!("format = 1\nx = {}{}", "[".repeat(deep), "]".repeat(deep)),
        format!("format = 1\n[{}a]\n", "a.".repeat(deep)),
        format!("format = 1\nx = {}", "{a=".repeat(20_000)),
        CARTRIDGES.replace("[origin]", "surprise = 1\n[origin]"),
        CARTRIDGES.replace("1764028800", "-1"),
        CARTRIDGES.replace("9001", "4294967296"),
        format!("{CARTRIDGES}format = 1\n"),
        format!("{CARTRIDGES}[system]\n"),
    ];
    for text in &texts {
        let got = parse_custom(text);
        let start: String = text.chars().take(60).collect();
        let Err(DefinitionError::Syntax(message)) = got else {
            panic!("{start:?}: {got:?}");
        };
        assert!(message.chars().count() <= 200, "{start:?}");
    }
    // Cut anywhere: an answer, whatever it is.
    for end in 0..CARTRIDGES.len() {
        let _ = parse_custom(&CARTRIDGES[..end]);
    }
}

#[test]
fn a_machine_that_cannot_be_written_has_no_text() {
    let refused = |change: fn(&mut CustomSystemDraft)| {
        let mut draft = cartridges();
        change(&mut draft);
        let dir = tempfile::tempdir().unwrap();
        let written = write_custom(dir.path(), &draft, &Catalog::official());
        let left = fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(left, 0, "{:?}", draft.origin);
        let error = custom_text(&draft).unwrap_err();
        assert!(
            matches!(&written, Err(LibraryError::Definition(e)) if *e == error),
            "{error:?}, {written:?}"
        );
        error
    };
    use DefinitionError as E;
    assert_eq!(refused(|d| d.cores.clear()), E::NoCore);
    assert_eq!(refused(|d| d.id = "../x".into()), E::InvalidId);
    // Cartridges and CDs together.
    let mixed = refused(|d| d.extensions.push("cue".into()));
    assert_eq!(mixed, E::ForbiddenExtension("cue".into()));
    // Valid field by field, but no file so long would be read back.
    let long = refused(|d| d.ignored_firmware = vec!["a/".repeat(40_000) + "b"]);
    assert_eq!(long, E::TooLarge);
    // TOML integers are signed.
    let late = refused(|d| d.origin.created_unix = u64::MAX);
    assert_eq!(late, E::InvalidOrigin);
}

/// What only a catalog can tell is left to `validate_custom` and `write_custom`.
#[test]
fn a_text_says_nothing_of_the_systems_already_there() {
    let official = CARTRIDGES
        .replace("zzdemo", "megadrive")
        .replace("Demo - Fictional - Console", "Sega - Mega Drive - Genesis");
    let draft = parse_custom(&official).unwrap();
    let refusal = validate_custom(&draft, &Catalog::official(), true);
    assert_eq!(refusal, Err(DefinitionError::DuplicateId));

    let dir = tempfile::tempdir().unwrap();
    write_custom(dir.path(), &cartridges(), &Catalog::official()).unwrap();
    let catalog = Catalog::load(dir.path()).catalog;
    let same_database = parse_custom(&CARTRIDGES.replace("zzdemo", "zzother")).unwrap();
    assert_eq!(
        validate_custom(&same_database, &catalog, true),
        Err(DefinitionError::DuplicateDatabase)
    );
}

/// An error is shown to the user: what it quotes from the file cannot change how the message reads.
#[test]
fn an_error_never_quotes_a_control_or_bidirectional_character() {
    let bad = "x\u{202E}y\\U00000007z";
    let texts = [
        CARTRIDGES.replace("software", bad),
        CARTRIDGES.replace("dmo", bad),
        CARTRIDGES.replace("no-intro", bad),
        CARTRIDGES.replace("list = [\"demo_core\"]", &format!("list = [\"{bad}\"]")),
        CARTRIDGES.replace("demo/bios.bin", &format!("../{bad}")),
        CARTRIDGES.replace("[origin]", &format!("[origin]\n\"{bad}\" = 1")),
        CDS.replace("cue", bad),
    ];
    for text in texts {
        let message = parse_custom(&text).unwrap_err().to_string();
        assert!(message.contains("xyz"), "{message:?}");
        assert!(
            !message.contains(|c: char| c.is_control() || c == '\u{202E}'),
            "{message:?}"
        );
    }
}

// ---- the depth of a text, bounded before the parser recurses ----

/// 1 MiB is the stack of the main thread of Windows. An overflow kills the whole test binary.
fn on_a_stack_of<T: Send + 'static>(kib: usize, work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(kib * 1024)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

/// `a.a.a = { a.a.a = { … } }`: `tables` inline tables, each one under a key of `parts` parts.
fn dotted_inline_tables(parts: usize, tables: usize) -> String {
    let key = vec!["a"; parts].join(".");
    format!(
        "{}{key} = 1{}",
        format!("{key} = {{ ").repeat(tables),
        " }".repeat(tables)
    )
}

/// The parser bounds the parts of a key and the inline tables, each alone, not one times the other.
#[test]
fn dotted_keys_in_inline_tables_do_not_overflow_the_stack() {
    let text = dotted_inline_tables(79, 78);
    assert!(text.len() < 16 * 1024, "{}", text.len());
    let got = on_a_stack_of(1024, move || parse_custom(&text));
    assert!(matches!(got, Err(DefinitionError::Syntax(_))), "{got:?}");
}

/// Only the structure counts: not what a string or a comment holds, whatever its quotes.
#[test]
fn brackets_and_dots_in_strings_and_comments_are_not_depth() {
    let many = "[{.".repeat(50);
    let texts = [
        format!("# {many}\nx = 1 # ]}} {many}"),
        format!("x = \"{many}\""),
        format!("x = '{many}'"),
        format!("x = '''\n{many}\n' '' {many}'''''"),
        format!("x = \"\"\"\n{many}\n\" \"\" \\\"\"\" {many}\"\"\"\"\""),
        format!("x = \"\\\\\" # {many}"),
        format!("x = \"\\\"{many}\""),
        format!("x = '\\' # {many}"),
        format!("x = \"\" # {many}"),
        format!("\"{many}\".'{many}' = 1"),
        format!("\u{FEFF}\"{many}\" = 1"),
        format!("x = [\n  \"{many}\", # {many}\r\n  '{many}',\r\n]\r\n"),
    ];
    for text in texts {
        let got = parse_bounded_toml(&text);
        assert!(got.is_ok(), "{got:?}: {text}");
    }
    // In a definition: read as before, and refused for what it is.
    let commented = CARTRIDGES.replace("[cores]", &format!("# {many}\n[cores]"));
    assert_eq!(parse_custom(&commented).unwrap(), cartridges());
    let long = format!("Demo {many}");
    assert_eq!(
        parse_custom(&CARTRIDGES.replace("Demo System", &long)),
        Err(DefinitionError::InvalidName)
    );
}

/// The parser goes on after an error: a closing bracket it skips must not count as one.
#[test]
fn a_wrong_bracket_does_not_hide_the_depth() {
    let key = ["a"; 8].join(".");
    for wrong in ["{ ] ", "{ x = 1 ] , ", "{ ]]]] "] {
        let text = format!(
            "x = {}1{}",
            format!("{wrong}{key} = ").repeat(78),
            " }".repeat(78)
        );
        let got = on_a_stack_of(128, move || parse_bounded_toml(&text));
        assert!(
            matches!(got, Err(DefinitionError::Syntax(_))),
            "{wrong}: {got:?}"
        );
    }
}

#[test]
fn each_form_of_nesting_has_its_limit() {
    let key = |parts: usize| vec!["a"; parts].join(".");
    let arrays = |n: usize| format!("x = {}{}", "[".repeat(n), "]".repeat(n));
    // `[[a]]`, then `[[a.a]]`…: each one inside the last element of the one before.
    let tables = |n: usize| -> String { (1..=n).map(|i| format!("[[{}]]\n", key(i))).collect() };
    let forms: [(&str, String, String); 6] = [
        (
            "dotted key",
            format!("{} = 1", key(8)),
            format!("{} = 1", key(9)),
        ),
        ("table", format!("[{}]", key(8)), format!("[{}]", key(9))),
        ("arrays of tables", tables(8), tables(9)),
        ("arrays", arrays(4), arrays(5)),
        (
            "inline tables",
            dotted_inline_tables(1, 4),
            dotted_inline_tables(1, 5),
        ),
        // The deepest text accepted.
        (
            "all together",
            tables(8) + &dotted_inline_tables(8, 4),
            tables(8) + &dotted_inline_tables(8, 5),
        ),
    ];
    for (form, accepted, refused) in forms {
        let got = on_a_stack_of(1024, move || {
            parse_bounded_toml(&accepted).map(|table| table.clone() == table)
        });
        assert_eq!(got, Ok(true), "{form}");
        assert_eq!(
            parse_bounded_toml(&refused),
            Err(DefinitionError::Syntax("nested too deeply".into())),
            "{form}"
        );
    }
    // Many tables side by side are not deep.
    let wide = format!("x = [{}]", "{ a.b = [1.5, 2.5] }, ".repeat(500));
    assert!(parse_bounded_toml(&wide).is_ok());
}

/// Quotes that open no string for the parser: what follows them is structure.
#[test]
fn a_false_string_does_not_hide_the_depth() {
    let deep = dotted_inline_tables(79, 78);
    let texts = [
        format!("x = \"open\n{deep}\n\""),
        format!("x = 'open\n{deep}\n'"),
        format!("x = it's\n{deep}\n'"),
        format!("x = a\"\"\"\n{deep}\n\"\"\""),
        format!("x = \"\"\n{deep}\n\"\""),
        format!("x = '\\'\n{deep}\n''"),
        format!("x = '''\\'''\n{deep}\n''''''"),
        format!("x = \"\"\"a\"\"\"\"\"\n{deep}\n\"\"\"\"\"\""),
        format!("# \"\"\"\n{deep}\n# \"\"\""),
        format!("# '''\r{deep}\n# '''"),
        format!("\u{FEFF}'x' = 1\n{deep}"),
    ];
    for text in texts {
        let start: String = text.chars().take(20).collect();
        let got = on_a_stack_of(1024, move || parse_bounded_toml(&text));
        assert!(
            matches!(got, Err(DefinitionError::Syntax(_))),
            "{start:?}: {got:?}"
        );
    }
}
