//! 8.5: reading the two arcade lists of libretro-database (design v8.5 section 3), an untrusted input: their real
//! shapes on short made-up extracts, then every bound. A refused file gives no list and never a panic.

use std::fmt::Write as _;

use emu_library::{ArcadeList, LibraryError};

/// Shape of the FinalBurn Neo list.
const FBNEO: &str = r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//FinalBurn Neo//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">

<datafile>
	<header>
		<name>FinalBurn Neo - Arcade Games</name>
		<description>FinalBurn Neo Arcade Games</description>
		<clrmamepro forcenodump="ignore"/>
	</header>
	<game isbios="yes" name="demobios" sourcefile="demo/d_demo.cpp">
		<comment>BIOS only</comment>
		<description>Demo System</description>
		<rom name="sp-s2.sp1" size="131072" crc="9036d879"/>
		<driver status="good"/>
	</game>
	<game name="tanks" romof="demobios" sourcefile="demo/d_tanks.cpp">
		<description>Tanks &amp; Bombs &#40;World, Rev B&#x29;</description>
		<year>1986</year>
		<manufacturer>Demo</manufacturer>
		<rom name="tanks.1a" size="4096" crc="1f6cadad"/>
		<rom name="pic16c57" size="2048" status="nodump"/>
		<video type="raster" orientation="horizontal" width="320" height="224" aspectx="4" aspecty="3"/>
		<driver status="good"/>
	</game>
</datafile>
"#;

/// Shape of the MAME 2003-Plus list.
const MAME: &str = r#"<?xml version="1.0"?>
<!DOCTYPE mame [
<!ELEMENT mame (game+)>
	<!ELEMENT game (description, year?, rom*, dipswitch*)>
		<!ATTLIST game name CDATA #REQUIRED>
		<!ATTLIST game runnable (yes|no) "yes">
]>

<mame>
	<game name="robots">
		<description>Robots (Japan set 1)</description>
		<driver>robots</driver>
		<rom name="robots.6e" size="4096" crc="fee263b3" sha1="87117ba5082cd7a615b4ec7c02dd819003fbd669" region="cpu1" offset="0"/>
		<dipswitch name="Coinage">
			<dipvalue name="1 Coin/1 Credit" default="yes"/>
		</dipswitch>
		<driver status="good" color="good" sound="good" palettesize="16"/>
	</game>
	<game runnable="no" name="otherbios">
		<description>Other System</description>
	</game>
</mame>
"#;

fn load(text: impl AsRef<[u8]>) -> Result<ArcadeList, LibraryError> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("list.xml");
    std::fs::write(&path, text).unwrap();
    ArcadeList::load(&path)
}

#[test]
fn the_two_real_shapes_are_read() {
    let list = load(FBNEO).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list.title("tanks"), Some("Tanks & Bombs (World, Rev B)"));
    assert!(!list.is_bios("tanks"));
    assert_eq!(list.title("demobios"), Some("Demo System"));
    assert!(list.is_bios("demobios"));
    assert_eq!(list.title("nothing"), None);
    assert!(!list.is_bios("nothing"));

    let list = load(MAME).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list.title("robots"), Some("Robots (Japan set 1)"));
    assert!(list.is_bios("otherbios") && !list.is_bios("robots"));
}

/// A list of these games, each given as `(attributes, content)`.
fn list_of(games: &[(&str, &str)]) -> String {
    let mut text = String::from("<datafile>");
    for (attributes, content) in games {
        write!(text, "<game {attributes}>{content}</game>").unwrap();
    }
    text + "</datafile>"
}

fn message(text: impl AsRef<[u8]>) -> String {
    match load(text).unwrap_err() {
        LibraryError::ArcadeList { message, .. } => message,
        other => panic!("{other}"),
    }
}

#[test]
fn a_file_that_is_not_a_list_is_refused() {
    for (text, expected) in [
        ("", "no game in the list"),
        ("<datafile></datafile>", "no game in the list"),
        ("404: Not Found", "no game in the list"),
        (
            "<!DOCTYPE html><html><body><game name=\"x\"/></body></html>",
            "no game in the list",
        ),
        ("<html><head><br></head></html>", "malformed XML"),
        ("<datafile><game name=\"x\"></datafile>", "malformed XML"),
        ("<datafile><game name=\"x\"/>", "malformed XML"),
        ("<datafile><game name=\"x\"/></datafile", "malformed XML"),
        ("<datafile><game name=\"x/></datafile>", "malformed XML"),
    ] {
        assert_eq!(message(text), expected, "{text}");
    }
    assert_eq!(message(b"<datafile>\xff</datafile>"), "text is not UTF-8");
    let missing = tempfile::tempdir().unwrap().path().join("none.xml");
    assert!(matches!(
        ArcadeList::load(&missing),
        Err(LibraryError::Io { .. })
    ));
}

#[test]
fn an_oversized_file_is_refused_before_it_is_parsed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.xml");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(64 * 1024 * 1024 + 1).unwrap();
    assert!(matches!(
        ArcadeList::load(&path),
        Err(LibraryError::TooLarge { .. })
    ));
}

#[test]
fn an_entity_of_the_document_is_never_expanded() {
    let bomb = |place: &str| {
        format!(
            "<!DOCTYPE d [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;\"><!ENTITY f SYSTEM \"file:///etc/passwd\">]>\
             <datafile>{place}</datafile>"
        )
    };
    for entity in ["&b;", "&f;", "&eacute;", "&#0;", "&#x110000;"] {
        let title = format!("<game name=\"x\"><description>{entity}</description></game>");
        let refused = message(bomb(&title));
        assert_eq!(refused, "malformed XML", "{entity}");
    }
    assert_eq!(message(bomb("<game name=\"&b;\"/>")), "malformed XML");
}

#[test]
fn a_game_out_of_bounds_is_left_out_and_the_others_stay() {
    let good = ("name=\"good\"", "<description>Good</description>");
    let title = |t: String| format!("<description>{t}</description>");
    let accepted: &[(String, String)] = &[
        (format!("name=\"{}\"", "x".repeat(32)), String::new()),
        ("name=\"x\"".into(), title("t".repeat(256))),
        (
            "name=\"x\"".into(),
            format!("<rom name=\"{}\"/>", "r".repeat(256)),
        ),
        ("name=\"x\"".into(), "<rom name=\"r\"/>".repeat(2_000)),
    ];
    let left_out: &[(String, String)] = &[
        (String::new(), String::new()),
        ("name=\"\"".into(), String::new()),
        (format!("name=\"{}\"", "x".repeat(33)), String::new()),
        ("name=\"../x\"".into(), String::new()),
        ("name=\"caf\u{e9}\"".into(), String::new()),
        ("name=\"x\"".into(), title("t".repeat(257))),
        ("name=\"x\"".into(), title("&amp;".repeat(100_000))),
        ("name=\"x\"".into(), title("a\u{202e}b".into())),
        ("name=\"x\"".into(), title("a&#7;b".into())),
        ("name=\"x\"".into(), "<rom size=\"1\"/>".into()),
        (
            "name=\"x\"".into(),
            format!("<rom name=\"{}\"/>", "r".repeat(257)),
        ),
        ("name=\"x\"".into(), "<rom name=\"r\"/>".repeat(2_001)),
    ];
    for (cases, expected) in [(accepted, 2), (left_out, 1)] {
        for (attributes, content) in cases {
            let list = load(list_of(&[(attributes, content), good])).unwrap();
            assert_eq!(list.len(), expected, "{attributes} {content:.60}");
            assert_eq!(list.title("good"), Some("Good"));
        }
    }
}

#[test]
fn a_file_out_of_bounds_is_refused_whole() {
    let games = |n: usize| {
        let mut text = String::from("<datafile>");
        for i in 0..n {
            write!(text, "<game name=\"g{i}\"/>").unwrap();
        }
        text + "</datafile>"
    };
    assert_eq!(load(games(50_000)).unwrap().len(), 50_000);
    assert_eq!(message(games(50_001)), "too many games");

    let files = |last: usize| {
        let game = format!(
            "<game name=\"g\">{}</game>",
            "<rom name=\"r\"/>".repeat(2_000)
        );
        let extra = "<rom name=\"r\"/>".repeat(last);
        format!("<d>{}<game name=\"h\">{extra}</game></d>", game.repeat(499))
    };
    assert_eq!(load(files(2_000)).unwrap().len(), 2);
    assert_eq!(message(files(2_001)), "too many files");

    let nested = |levels: usize| {
        let (open, close) = ("<a>".repeat(levels), "</a>".repeat(levels));
        list_of(&[("name=\"x\"", &format!("{open}{close}"))])
    };
    assert_eq!(load(nested(6)).unwrap().len(), 1);
    assert_eq!(message(nested(7)), "nested too deeply");
    assert_eq!(message("<a>".repeat(1_000_000)), "nested too deeply");
}

#[test]
fn a_name_is_found_in_lower_case_and_its_first_game_wins() {
    let list = load(list_of(&[
        ("name=\"OutRunA\"", "<description>First</description>"),
        ("name=\"outruna\"", "<description>Second</description>"),
        ("name=\"untitled\"", "<year>1986</year>"),
    ]))
    .unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list.title("outruna"), Some("First"));
    assert_eq!(list.title("untitled"), Some("untitled"));
}

/// Cut anywhere, or with one byte changed: a list or a refusal, never a panic nor a long wait.
#[test]
fn a_damaged_list_never_panics() {
    for text in [FBNEO, MAME] {
        for cut in 0..text.len() {
            let _ = load(&text.as_bytes()[..cut]);
        }
        for at in 0..text.len() {
            for byte in [b'<', b'>', b'"', b'&', 0, 0xff] {
                let mut bytes = text.as_bytes().to_vec();
                bytes[at] = byte;
                let _ = load(&bytes);
            }
        }
    }
    let wide = "a=\"\" ".repeat(1_000_000);
    let list = load(list_of(&[(&format!("{wide} name=\"x\""), "")])).unwrap();
    assert_eq!(list.len(), 1);
}

/// Time to read a real list, given by its path: `EMU_ARCADE_LISTS=<a.xml>:<b.xml>` (`;` under Windows).
#[test]
#[ignore = "needs the real lists; run with --release --nocapture"]
fn time_to_read_the_real_lists() {
    let paths = std::env::var_os("EMU_ARCADE_LISTS").expect("EMU_ARCADE_LISTS");
    for path in std::env::split_paths(&paths) {
        let start = std::time::Instant::now();
        let list = ArcadeList::load(&path).unwrap();
        println!("{} games in {:?}", list.len(), start.elapsed());
    }
}
