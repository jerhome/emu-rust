//! Cover sources and DAT download against wiremock (no real network). Every log line of the process is captured
//! at TRACE level and checked for credentials.

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use emu_assets::http::{CancelToken, HttpClient, HttpConfig};
use emu_assets::{
    AssetError, CoverChain, CoverQuery, CoverSource, CoverSourceKind, DatDownload, IgdbCredentials,
    IgdbSource, ImageFormat, LibretroThumbnails, ScreenScraperCredentials, ScreenScraperSource,
    Secret, dat_url, download_dat,
};
use wiremock::matchers::{body_string_contains, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const DEV_PASSWORD: &str = "devpw-S3CRET-4f1a";
const USER_PASSWORD: &str = "userpw-S3CRET-9b2c";
const IGDB_SECRET: &str = "igdb-S3CRET-77de";
const FIXTURE_TOKEN: &str = "fixture-not-a-real-token";

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/covers/");

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{DATA}{rel}")).unwrap()
}

#[derive(Clone)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn logs() -> &'static Arc<Mutex<Vec<u8>>> {
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    LOGS.get_or_init(|| {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer = Capture(buffer.clone());
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buffer
    })
}

fn assert_no_secret(text: &str) {
    for secret in [DEV_PASSWORD, USER_PASSWORD, IGDB_SECRET, FIXTURE_TOKEN] {
        assert!(!text.contains(secret), "secret leaked: {text}");
    }
    let logged = String::from_utf8_lossy(&logs().lock().unwrap()).into_owned();
    for secret in [DEV_PASSWORD, USER_PASSWORD, IGDB_SECRET, FIXTURE_TOKEN] {
        assert!(!logged.contains(secret), "secret in logs: {logged}");
    }
}

/// The blocking client must not run inside tokio: wiremock gets its own runtime.
struct Server {
    server: MockServer,
    rt: tokio::runtime::Runtime,
}

impl Server {
    fn start() -> Self {
        logs();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let server = rt.block_on(MockServer::start());
        Self { server, rt }
    }

    fn uri(&self) -> String {
        self.server.uri()
    }

    fn mount(&self, mock: Mock) {
        self.rt.block_on(mock.mount(&self.server));
    }

    /// Paths of every request received, in order.
    fn paths(&self) -> Vec<String> {
        self.rt
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .map(|r| r.url.path().to_owned())
            .collect()
    }

    fn hits(&self, route: &str) -> usize {
        self.rt
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path() == route)
            .count()
    }

    /// Fixture JSON with `{BASE}` replaced by the server URI.
    fn json(&self, rel: &str) -> String {
        String::from_utf8(fixture(rel))
            .unwrap()
            .replace("{BASE}", &self.uri())
    }
}

fn client() -> HttpClient {
    HttpClient::new(HttpConfig {
        allow_loopback_http: true,
        timeout: Duration::from_secs(10),
        ..HttpConfig::default()
    })
    .unwrap()
}

fn png() -> Vec<u8> {
    fixture("images/valid.png")
}

fn query(title: &str) -> CoverQuery {
    CoverQuery {
        title: title.into(),
        identified: true,
        file_name: format!("{title}.sfc"),
        size: 524_288,
        crc32: Some(0xDEAD_BEEF),
        sha1: Some([0x11; 20]),
        database: "Nintendo - Super Nintendo Entertainment System".into(),
        screenscraper_system: Some(4),
        igdb_platform: Some(19),
        title_screen: false,
    }
}

// ----------------------------------------------------------------------------------------------------------------
// libretro-thumbnails

/// Paths as wiremock sees them (percent-encoded).
const SNES: &str = "/Nintendo%20-%20Super%20Nintendo%20Entertainment%20System/Named_Boxarts";

#[test]
fn libretro_found_and_absent() {
    let s = Server::start();
    s.mount(
        Mock::given(method("GET"))
            .and(path(
                format!("{SNES}/Fictional_%20Quest_%20%28USA%29.png").as_str(),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    let mut source =
        LibretroThumbnails::with_bases(client(), &format!("{}/raw/", s.uri()), &s.uri());
    let found = source
        .fetch(&query("Fictional: Quest? (USA)"))
        .unwrap()
        .unwrap();
    assert_eq!(found.source, CoverSourceKind::LibretroThumbnails);
    assert_eq!(found.format, ImageFormat::Png);
    assert_eq!(found.bytes, png());
    // Unknown title: wiremock answers 404.
    assert_eq!(source.fetch(&query("Nothing")).unwrap(), None);
}

#[test]
fn libretro_invalid_image_and_size_limit() {
    let s = Server::start();
    s.mount(
        Mock::given(path(format!("{SNES}/Bad.png").as_str())).respond_with(
            ResponseTemplate::new(200).set_body_bytes(fixture("images/huge-header.png")),
        ),
    );
    s.mount(
        Mock::given(path(format!("{SNES}/Big.png").as_str())).respond_with(
            ResponseTemplate::new(200).set_body_bytes(vec![0u8; 8 * 1024 * 1024 + 1]),
        ),
    );
    let mut source =
        LibretroThumbnails::with_bases(client(), &format!("{}/raw/", s.uri()), &s.uri());
    assert!(matches!(
        source.fetch(&query("Bad")),
        Err(AssetError::InvalidImage(_))
    ));
    assert!(matches!(
        source.fetch(&query("Big")),
        Err(AssetError::TooLarge { .. })
    ));
}

#[test]
fn https_only_outside_loopback_tests() {
    let strict = HttpClient::new(HttpConfig::default()).unwrap();
    let mut source = LibretroThumbnails::with_bases(
        strict,
        "http://example.invalid/",
        "http://example.invalid/",
    );
    assert!(matches!(
        source.fetch(&query("x")),
        Err(AssetError::UrlRefused)
    ));
}

const RAW_SNES: &str = "/raw/Nintendo_-_Super_Nintendo_Entertainment_System/master/Named_Boxarts";

fn mirrors(s: &Server) -> LibretroThumbnails {
    LibretroThumbnails::with_bases(client(), &format!("{}/raw/", s.uri()), &s.uri())
}

fn titled(n: u32) -> CoverQuery {
    query(&format!("Game {n}"))
}

fn unidentified(n: u32) -> CoverQuery {
    let mut q = titled(n);
    q.identified = false;
    q.database = "Atari - ST".into();
    q
}

#[test]
fn libretro_raw_first_and_exact_url() {
    let s = Server::start();
    s.mount(
        Mock::given(method("GET"))
            .and(path(
                format!("{RAW_SNES}/Super%20Mario%20World_%20%28USA%29.png").as_str(),
            ))
            .and(header(
                "user-agent",
                concat!("emu-rust/", env!("CARGO_PKG_VERSION")),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    let mut source = mirrors(&s);
    let found = source
        .fetch(&query("Super Mario World: (USA)"))
        .unwrap()
        .unwrap();
    assert_eq!(found.bytes, png());
    // The fallback was never asked.
    let total =
        s.rt.block_on(s.server.received_requests())
            .unwrap_or_default()
            .len();
    assert_eq!(total, 1);
}

#[test]
fn libretro_falls_back_when_raw_misses() {
    let s = Server::start();
    s.mount(
        Mock::given(path(format!("{SNES}/Only%20Fallback.png").as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    let mut source = mirrors(&s);
    assert!(source.fetch(&query("Only Fallback")).unwrap().is_some());
}

#[test]
fn libretro_redirect_is_inconclusive_and_not_followed() {
    let s = Server::start();
    s.mount(
        Mock::given(path(format!("{RAW_SNES}/Moved.png").as_str())).respond_with(
            ResponseTemplate::new(302).insert_header("location", format!("{}/elsewhere", s.uri())),
        ),
    );
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    assert!(matches!(
        chain.fetch(&query("Moved")),
        Err(AssetError::Http { status: 302 })
    ));
    assert_eq!(s.hits("/elsewhere"), 0);
    assert_eq!(chain.stats().missing, 0);
    assert_eq!(chain.stats().errors, 1);
}

#[test]
fn libretro_429_stops_the_source_for_the_session() {
    let s = Server::start();
    s.mount(
        Mock::given(path(format!("{RAW_SNES}/A.png").as_str()))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1")),
    );
    s.mount(
        Mock::given(path(format!("{SNES}/A.png").as_str()))
            .respond_with(ResponseTemplate::new(403)),
    );
    let mut source = mirrors(&s);
    assert!(matches!(
        source.fetch(&query("A")),
        Err(AssetError::Quota { retry_after: None })
    ));
    assert!(matches!(
        source.fetch(&query("A")),
        Err(AssetError::Quota { retry_after: None })
    ));
    // Neither mirror was asked again.
    assert_eq!(s.hits(&format!("{RAW_SNES}/A.png")), 1);
    assert_eq!(s.hits(&format!("{SNES}/A.png")), 1);
    source.reset();
    let _ = source.fetch(&query("A"));
    assert_eq!(s.hits(&format!("{RAW_SNES}/A.png")), 2);
}

fn mount_png(s: &Server, route: &str) {
    s.mount(
        Mock::given(path(route)).respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
}

#[test]
fn libretro_drops_the_language_group_but_keeps_the_region() {
    let s = Server::start();
    mount_png(&s, &format!("{RAW_SNES}/Dune%20%28USA%29.png"));
    let mut source = mirrors(&s);
    assert!(
        source
            .fetch(&query("Dune (USA) (En,Fr,De,Es,It)"))
            .unwrap()
            .is_some()
    );
    // The full name on both mirrors first.
    assert_eq!(
        s.paths(),
        [
            format!("{RAW_SNES}/Dune%20%28USA%29%20%28En%2CFr%2CDe%2CEs%2CIt%29.png"),
            format!("{SNES}/Dune%20%28USA%29%20%28En%2CFr%2CDe%2CEs%2CIt%29.png"),
            format!("{RAW_SNES}/Dune%20%28USA%29.png"),
        ]
    );
}

/// Names asked to the GitHub mirror, as wiremock sees them, for a game nobody has.
fn raw_names_asked(title: &str, identified: bool) -> Vec<String> {
    let s = Server::start();
    let mut q = query(title);
    q.identified = identified;
    assert_eq!(mirrors(&s).fetch(&q).unwrap(), None);
    let raw = format!("{RAW_SNES}/");
    s.paths()
        .iter()
        .filter_map(|p| p.strip_prefix(&raw).map(str::to_owned))
        .collect()
}

#[test]
fn libretro_drops_the_revision_after_the_languages() {
    assert_eq!(
        raw_names_asked("A (Europe) (En,Fr) (Rev 1)", true),
        [
            "A%20%28Europe%29%20%28En%2CFr%29%20%28Rev%201%29.png",
            "A%20%28Europe%29%20%28Rev%201%29.png",
            "A%20%28Europe%29.png",
        ]
    );
    // A revision without languages: two names. Same for a game no DAT identified.
    for identified in [true, false] {
        assert_eq!(
            raw_names_asked("B (USA) (Rev A)", identified),
            ["B%20%28USA%29%20%28Rev%20A%29.png", "B%20%28USA%29.png"]
        );
    }
    // Region codes of languages; disc and any other mention stay.
    assert_eq!(
        raw_names_asked("C (Asia) (En-US,Zh-Hant) (Disc 2)", true),
        [
            "C%20%28Asia%29%20%28En-US%2CZh-Hant%29%20%28Disc%202%29.png",
            "C%20%28Asia%29%20%28Disc%202%29.png",
        ]
    );
    assert_eq!(
        raw_names_asked("D (Japan) (Ja) (Beta)", true),
        [
            "D%20%28Japan%29%20%28Ja%29%20%28Beta%29.png",
            "D%20%28Japan%29%20%28Beta%29.png",
        ]
    );
    // Not language codes: untouched, one name.
    assert_eq!(
        raw_names_asked("E (USA, Europe) (SGB,En) (en)", true),
        ["E%20%28USA%2C%20Europe%29%20%28SGB%2CEn%29%20%28en%29.png"]
    );
}

#[test]
fn libretro_asks_a_plain_name_once_per_mirror() {
    let s = Server::start();
    assert_eq!(mirrors(&s).fetch(&query("Plain (USA)")).unwrap(), None);
    assert_eq!(
        s.paths(),
        [
            format!("{RAW_SNES}/Plain%20%28USA%29.png"),
            format!("{SNES}/Plain%20%28USA%29.png"),
        ]
    );
}

#[test]
fn libretro_prefers_the_full_name_of_the_fallback() {
    let s = Server::start();
    mount_png(&s, &format!("{SNES}/F%20%28USA%29%20%28Rev%201%29.png"));
    mount_png(&s, &format!("{RAW_SNES}/F%20%28USA%29.png"));
    assert!(
        mirrors(&s)
            .fetch(&query("F (USA) (Rev 1)"))
            .unwrap()
            .is_some()
    );
    assert_eq!(s.hits(&format!("{RAW_SNES}/F%20%28USA%29.png")), 0);
}

#[test]
fn libretro_a_failing_mirror_is_not_asked_the_other_names() {
    for status in [500, 302] {
        let s = Server::start();
        s.mount(
            Mock::given(path(format!("{RAW_SNES}/G%20%28Ja%29.png").as_str()))
                .respond_with(ResponseTemplate::new(status)),
        );
        let err = mirrors(&s).fetch(&query("G (Ja)")).unwrap_err();
        assert!(matches!(err, AssetError::Http { status: got } if got == status));
        assert_eq!(
            s.paths(),
            [
                format!("{RAW_SNES}/G%20%28Ja%29.png"),
                format!("{SNES}/G%20%28Ja%29.png"),
                format!("{SNES}/G.png"),
            ]
        );
        // The next game asks it again.
        assert!(mirrors(&s).fetch(&query("H")).unwrap().is_none());
        assert_eq!(s.hits(&format!("{RAW_SNES}/H.png")), 1);
    }
}

/// Witness covers as asked to the GitHub mirror (after `/raw/`): Mega Drive, then NES, then Game Boy.
const WITNESS_MD: &str = "Sega_-_Mega_Drive_-_Genesis/master/Named_Boxarts/Sonic%20The%20Hedgehog%20%28USA%2C%20Europe%29.png";
const WITNESS_NES: &str = "Nintendo_-_Nintendo_Entertainment_System/master/Named_Boxarts/Super%20Mario%20Bros.%20%28World%29.png";
const WITNESS_GB: &str =
    "Nintendo_-_Game_Boy/master/Named_Boxarts/Tetris%20%28World%29%20%28Rev%201%29.png";
/// The same three on the fallback host.
const THUMBS_MD: &str = "/Sega%20-%20Mega%20Drive%20-%20Genesis/Named_Boxarts/Sonic%20The%20Hedgehog%20%28USA%2C%20Europe%29.png";
const THUMBS_NES: &str = "/Nintendo%20-%20Nintendo%20Entertainment%20System/Named_Boxarts/Super%20Mario%20Bros.%20%28World%29.png";
const THUMBS_GB: &str =
    "/Nintendo%20-%20Game%20Boy/Named_Boxarts/Tetris%20%28World%29%20%28Rev%201%29.png";

fn raw_witness(witness: &str) -> String {
    format!("/raw/{witness}")
}

/// Every witness present on both mirrors.
fn mount_witnesses(s: &Server) {
    for witness in [WITNESS_MD, WITNESS_NES, WITNESS_GB] {
        mount_png(s, &raw_witness(witness));
    }
    for witness in [THUMBS_MD, THUMBS_NES, THUMBS_GB] {
        mount_png(s, witness);
    }
}

#[test]
fn libretro_counts_one_absence_per_game_whatever_the_names() {
    let s = Server::start();
    mount_witnesses(&s);
    let mut source = mirrors(&s);
    // 3 names each: 7 games are 21 answers 404 per mirror, but 7 absences.
    for n in 0..7 {
        let title = format!("Game {n} (En) (Rev 1)");
        assert_eq!(source.fetch(&query(&title)).unwrap(), None);
    }
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 0);
    assert_eq!(source.fetch(&titled(7)).unwrap(), None);
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 1);
    assert_eq!(s.hits(THUMBS_MD), 1);
}

#[test]
fn libretro_a_witness_found_means_the_absences_are_true() {
    let s = Server::start();
    // Mega Drive witness renamed: the next one is asked, and the third never.
    mount_png(&s, &raw_witness(WITNESS_NES));
    mount_png(&s, THUMBS_NES);
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    // A single system is enough to ask.
    for n in 0..16 {
        assert!(matches!(chain.fetch(&titled(n)), Ok(None)), "{n}");
    }
    assert_eq!(chain.stats().missing, 16);
    assert!(!chain.stats().source_broken);
    // Asked at the 8th and, the counter being back to zero, at the 16th.
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 2);
    assert_eq!(s.hits(&raw_witness(WITNESS_NES)), 2);
    assert_eq!(s.hits(&raw_witness(WITNESS_GB)), 0);
    assert_eq!(s.hits(THUMBS_GB), 0);
}

/// 7 absences per mirror, then the 8th game.
fn eighth_absence(s: &Server, source: &mut LibretroThumbnails) -> Result<bool, AssetError> {
    for n in 0..7 {
        assert_eq!(source.fetch(&titled(n)).unwrap(), None);
    }
    assert_eq!(s.paths().len(), 14);
    source.fetch(&titled(7)).map(|found| found.is_some())
}

#[test]
fn libretro_a_refused_witness_stops_the_mirror() {
    for status in [403, 429] {
        let s = Server::start();
        for witness in [raw_witness(WITNESS_MD), THUMBS_MD.to_owned()] {
            s.mount(
                Mock::given(path(witness.as_str())).respond_with(ResponseTemplate::new(status)),
            );
        }
        let mut source = mirrors(&s);
        assert!(matches!(
            eighth_absence(&s, &mut source),
            Err(AssetError::Quota { retry_after: None })
        ));
        // No insistence: neither another witness nor another game.
        assert!(source.fetch(&titled(8)).is_err());
        assert_eq!(s.paths().len(), 18);
    }
}

#[test]
fn libretro_an_unreadable_witness_concludes_nothing() {
    for answer in [
        ResponseTemplate::new(500),
        ResponseTemplate::new(302).insert_header("location", "/elsewhere"),
        ResponseTemplate::new(400),
        ResponseTemplate::new(200).set_body_string("not an image"),
    ] {
        let s = Server::start();
        for witness in [raw_witness(WITNESS_MD), THUMBS_MD.to_owned()] {
            s.mount(Mock::given(path(witness.as_str())).respond_with(answer.clone()));
        }
        let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
        for n in 0..7 {
            assert!(matches!(chain.fetch(&titled(n)), Ok(None)));
        }
        // Not recorded absent, and the check starts again at the next absence.
        assert!(chain.fetch(&titled(7)).is_err());
        assert!(chain.fetch(&titled(8)).is_err());
        assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 2);
        assert_eq!(s.hits(&raw_witness(WITNESS_GB)), 2);
        let stats = chain.stats();
        assert_eq!((stats.missing, stats.errors), (7, 2), "{answer:?}");
        assert!(!stats.source_broken);
    }
}

#[test]
fn libretro_an_unreadable_witness_outweighs_the_other_mirror() {
    let s = Server::start();
    s.mount(
        Mock::given(path(raw_witness(WITNESS_MD).as_str()))
            .respond_with(ResponseTemplate::new(503)),
    );
    mount_png(&s, THUMBS_MD);
    assert!(matches!(
        eighth_absence(&s, &mut mirrors(&s)),
        Err(AssetError::Inconclusive)
    ));
}

#[test]
fn libretro_a_broken_mirror_lets_the_other_answer() {
    let s = Server::start();
    mount_png(&s, THUMBS_MD);
    mount_png(&s, &format!("{SNES}/Late.png"));
    let mut source = mirrors(&s);
    // The GitHub mirror is broken at the 8th game, the fallback is healthy: a true absence.
    assert!(!eighth_absence(&s, &mut source).unwrap());
    assert!(source.fetch(&query("Late")).unwrap().is_some());
    assert_eq!(s.hits(&format!("{RAW_SNES}/Late.png")), 0);
}

#[test]
fn libretro_a_broken_mirror_needs_the_other_proven_healthy() {
    for healthy in [true, false] {
        let s = Server::start();
        // One error on the fallback: its counter is one behind when the GitHub mirror is judged broken.
        s.mount(
            Mock::given(path(format!("{SNES}/Game%203.png").as_str()))
                .respond_with(ResponseTemplate::new(500)),
        );
        if healthy {
            mount_png(&s, THUMBS_MD);
        }
        let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
        for n in 0..7 {
            let got = chain.fetch(&titled(n));
            assert_eq!(matches!(got, Ok(None)), n != 3, "{n}: {got:?}");
        }
        assert_eq!(s.hits(THUMBS_MD), 0);
        let got = chain.fetch(&titled(7));
        assert_eq!(s.hits(&raw_witness(WITNESS_GB)), 1);
        if healthy {
            assert!(matches!(got, Ok(None)), "{got:?}");
            // Proven once for the session.
            assert!(matches!(chain.fetch(&titled(8)), Ok(None)));
            assert!(!chain.stats().source_broken);
        } else {
            assert!(matches!(got, Err(AssetError::SourceBroken)), "{got:?}");
            assert_eq!(chain.stats().missing, 6);
        }
        assert_eq!(s.hits(THUMBS_MD), 1);
    }
}

/// The GitHub mirror refuses every request.
fn mount_refusing_raw(s: &Server) {
    s.mount(
        Mock::given(wiremock::matchers::path_regex("^/raw/"))
            .respond_with(ResponseTemplate::new(429)),
    );
}

#[test]
fn libretro_a_refused_mirror_needs_the_other_proven_healthy() {
    for identified in [true, false] {
        let s = Server::start();
        mount_refusing_raw(&s);
        mount_png(&s, THUMBS_MD);
        let mut source = mirrors(&s);
        let mut q = titled(0);
        q.identified = identified;
        assert_eq!(source.fetch(&q).unwrap(), None);
        assert_eq!(source.fetch(&q).unwrap(), None);
        // Proven once for the session.
        assert_eq!(s.hits(THUMBS_MD), 1, "{identified}");
        // A reset forgets the proof.
        source.reset();
        assert_eq!(source.fetch(&q).unwrap(), None);
        assert_eq!(s.hits(THUMBS_MD), 2, "{identified}");

        let s = Server::start();
        mount_refusing_raw(&s);
        assert!(matches!(
            mirrors(&s).fetch(&q),
            Err(AssetError::SourceBroken)
        ));
        assert_eq!(s.hits(THUMBS_GB), 1, "{identified}");
    }
}

#[test]
fn libretro_a_refusal_between_two_names_asks_for_the_proof_too() {
    let s = Server::start();
    s.mount(
        Mock::given(path(format!("{RAW_SNES}/I.png").as_str()))
            .respond_with(ResponseTemplate::new(429)),
    );
    assert!(matches!(
        mirrors(&s).fetch(&query("I (Ja)")),
        Err(AssetError::SourceBroken)
    ));
}

#[test]
fn libretro_a_refused_witness_asks_for_the_proof_of_the_other_mirror() {
    let s = Server::start();
    mount_png(&s, &format!("{RAW_SNES}/Good.png"));
    mount_png(&s, &raw_witness(WITNESS_MD));
    s.mount(Mock::given(path(THUMBS_MD)).respond_with(ResponseTemplate::new(429)));
    let mut source = mirrors(&s);
    for n in 0..7 {
        assert_eq!(source.fetch(&titled(n)).unwrap(), None);
    }
    // Puts the GitHub counter back to zero only: the fallback reaches its 8th absence first.
    assert!(source.fetch(&query("Good")).unwrap().is_some());
    assert_eq!(source.fetch(&titled(7)).unwrap(), None);
    assert_eq!(s.hits(THUMBS_MD), 1);
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 1);
}

#[test]
fn libretro_a_witness_doubt_never_suspends_the_source() {
    let s = Server::start();
    s.mount(
        Mock::given(path(raw_witness(WITNESS_MD).as_str()))
            .respond_with(ResponseTemplate::new(503)),
    );
    mount_png(&s, THUMBS_MD);
    mount_png(&s, &format!("{SNES}/Late.png"));
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    for n in 0..7 {
        assert!(matches!(chain.fetch(&titled(n)), Ok(None)));
    }
    for n in 7..13 {
        assert!(
            matches!(chain.fetch(&titled(n)), Err(AssetError::Inconclusive)),
            "{n}"
        );
    }
    assert!(chain.fetch(&query("Late")).unwrap().is_some());
    assert!(!chain.offline());
}

/// One short of the check: no witness is asked.
fn seven_absences(chain: &mut CoverChain) {
    for n in 0..7 {
        let got = chain.fetch(&titled(n));
        assert!(matches!(got, Ok(None)), "{n}: {got:?}");
    }
}

fn inconclusive_absences(chain: &mut CoverChain, count: u32) {
    for n in 0..count {
        let got = chain.fetch(&titled(100 + n));
        assert!(matches!(got, Err(AssetError::Inconclusive)), "{n}: {got:?}");
    }
}

#[test]
fn libretro_stops_asking_the_witnesses_after_three_doubts() {
    for status in [500, 302] {
        let s = Server::start();
        s.mount(
            Mock::given(path(raw_witness(WITNESS_MD).as_str()))
                .respond_with(ResponseTemplate::new(status)),
        );
        mount_png(&s, THUMBS_MD);
        mount_png(&s, &format!("{RAW_SNES}/Good.png"));
        let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
        seven_absences(&mut chain);
        inconclusive_absences(&mut chain, 6);
        for witness in [WITNESS_MD, WITNESS_NES, WITNESS_GB] {
            assert_eq!(s.hits(&raw_witness(witness)), 3, "{status}");
        }
        assert_eq!(chain.stats().missing, 7);
        assert!(!chain.stats().source_broken);
        assert!(!chain.offline());

        // A cover found, then a reset: asked again, 3 times at most.
        assert!(chain.fetch(&query("Good")).unwrap().is_some());
        seven_absences(&mut chain);
        inconclusive_absences(&mut chain, 5);
        assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 6, "{status}");
        chain.reset();
        seven_absences(&mut chain);
        inconclusive_absences(&mut chain, 5);
        assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 9, "{status}");
    }
}

#[test]
fn libretro_a_witness_found_forgets_the_doubts() {
    let s = Server::start();
    let witness = raw_witness(WITNESS_MD);
    // Two doubts, one success, then doubts again.
    s.mount(
        Mock::given(path(witness.as_str()))
            .respond_with(ResponseTemplate::new(500))
            .up_to_n_times(2),
    );
    s.mount(
        Mock::given(path(witness.as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png()))
            .up_to_n_times(1),
    );
    s.mount(Mock::given(path(witness.as_str())).respond_with(ResponseTemplate::new(500)));
    mount_png(&s, THUMBS_MD);
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    seven_absences(&mut chain);
    inconclusive_absences(&mut chain, 2);
    assert!(matches!(chain.fetch(&titled(9)), Ok(None)));
    seven_absences(&mut chain);
    inconclusive_absences(&mut chain, 5);
    assert_eq!(s.hits(&witness), 6);
}

#[test]
fn libretro_a_bad_image_does_not_make_doubtful_absences_true() {
    let s = Server::start();
    s.mount(
        Mock::given(path(raw_witness(WITNESS_MD).as_str()))
            .respond_with(ResponseTemplate::new(500)),
    );
    s.mount(
        Mock::given(path(format!("{RAW_SNES}/Bad.png").as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_string("not an image")),
    );
    mount_png(&s, THUMBS_MD);
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    seven_absences(&mut chain);
    inconclusive_absences(&mut chain, 3);
    // The bad image itself is still "not found" for the chain.
    assert!(matches!(chain.fetch(&query("Bad")), Ok(None)));
    inconclusive_absences(&mut chain, 8);
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 3);
}

#[test]
fn libretro_stops_asking_for_the_proof_after_three_doubts() {
    let s = Server::start();
    mount_refusing_raw(&s);
    s.mount(Mock::given(path(THUMBS_MD)).respond_with(ResponseTemplate::new(500)));
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    // Past the 8th absence too, where both checks could ask.
    inconclusive_absences(&mut chain, 10);
    assert_eq!(s.hits(THUMBS_MD), 3);
    assert_eq!(chain.stats().missing, 0);
    assert!(!chain.stats().source_broken);
}

/// Answers 404 and cancels `token` while doing so.
fn cancelling(token: &CancelToken) -> impl wiremock::Respond + 'static {
    let token = token.clone();
    move |_: &wiremock::Request| {
        token.cancel();
        ResponseTemplate::new(404)
    }
}

#[test]
fn libretro_stops_asking_once_cancelled() {
    // During the first name.
    let s = Server::start();
    let token = CancelToken::new();
    s.mount(
        Mock::given(path(format!("{RAW_SNES}/J%20%28Ja%29.png").as_str()))
            .respond_with(cancelling(&token)),
    );
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    let got = chain.fetch_with_deadline(&query("J (Ja)"), Duration::from_secs(30), Some(&token));
    assert!(matches!(got, Err(AssetError::Cancelled)), "{got:?}");
    assert_eq!(s.paths().len(), 1);

    // During a witness.
    let s = Server::start();
    let token = CancelToken::new();
    s.mount(Mock::given(path(raw_witness(WITNESS_MD).as_str())).respond_with(cancelling(&token)));
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    for n in 0..7 {
        assert!(matches!(chain.fetch(&titled(n)), Ok(None)));
    }
    let got = chain.fetch_with_deadline(&titled(7), Duration::from_secs(30), Some(&token));
    assert!(matches!(got, Err(AssetError::Cancelled)), "{got:?}");
    assert_eq!(s.paths().len(), 17);
}

#[test]
fn libretro_stops_asking_once_the_time_is_spent() {
    let s = Server::start();
    s.mount(
        Mock::given(path(format!("{RAW_SNES}/K%20%28Ja%29.png").as_str()))
            .respond_with(ResponseTemplate::new(404).set_delay(Duration::from_millis(1500))),
    );
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    // Never an absence, and nothing held against the source, however often.
    for _ in 0..4 {
        let got = chain.fetch_with_deadline(&query("K (Ja)"), Duration::from_secs(1), None);
        assert!(matches!(got, Err(AssetError::Inconclusive)), "{got:?}");
    }
    assert_eq!(s.paths().len(), 4);
    assert_eq!(chain.stats().missing, 0);
    assert!(!chain.offline());
}

#[test]
fn libretro_counts_an_absence_when_every_name_it_was_asked_answered_404() {
    let s = Server::start();
    for n in 0..8 {
        mount_png(&s, &format!("{SNES}/Game%20{n}%20%28Ja%29.png"));
    }
    let mut source = mirrors(&s);
    // The GitHub mirror is asked the first name only: one absence per game all the same.
    for n in 0..8 {
        assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 0);
        let title = format!("Game {n} (Ja)");
        assert!(source.fetch(&query(&title)).unwrap().is_some());
    }
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 1);
}

#[test]
fn libretro_counts_no_absence_for_a_mirror_that_answered_something_else() {
    for answer in [
        ResponseTemplate::new(200).set_body_string("not an image"),
        ResponseTemplate::new(500),
    ] {
        let s = Server::start();
        for n in 0..10 {
            s.mount(
                Mock::given(path(format!("{RAW_SNES}/Game%20{n}.png").as_str()))
                    .respond_with(answer.clone()),
            );
        }
        mount_witnesses(&s);
        let mut source = mirrors(&s);
        // 404 on the full name, then something else on the second one.
        for n in 0..10 {
            assert!(source.fetch(&query(&format!("Game {n} (Ja)"))).is_err());
        }
        assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 0, "{answer:?}");
        assert_eq!(s.hits(THUMBS_MD), 1, "{answer:?}");
    }
}

#[test]
fn libretro_returns_a_found_cover_whatever_the_other_witnesses_say() {
    // Unreadable witness, then time running out while it is asked.
    for (witness, budget) in [
        (ResponseTemplate::new(503), Duration::from_secs(30)),
        (
            ResponseTemplate::new(404).set_delay(Duration::from_millis(1500)),
            Duration::from_secs(1),
        ),
    ] {
        let s = Server::start();
        s.mount(Mock::given(path(raw_witness(WITNESS_MD).as_str())).respond_with(witness));
        for n in 0..8 {
            mount_png(&s, &format!("{SNES}/Game%20{n}.png"));
        }
        let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
        for n in 0..8 {
            let got = chain.fetch_with_deadline(&titled(n), budget, None);
            assert!(matches!(got, Ok(Some(_))), "{n}: {got:?}");
        }
        assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 1);
    }
}

#[test]
fn libretro_a_bad_image_is_no_absence_when_a_mirror_refuses() {
    for answer in [
        ResponseTemplate::new(200).set_body_string("not an image"),
        ResponseTemplate::new(400),
    ] {
        let s = Server::start();
        mount_refusing_raw(&s);
        s.mount(Mock::given(path(format!("{SNES}/M.png").as_str())).respond_with(answer.clone()));
        let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
        for _ in 0..2 {
            let got = chain.fetch(&query("M"));
            assert!(
                matches!(got, Err(AssetError::Inconclusive)),
                "{answer:?}: {got:?}"
            );
        }
        assert_eq!(chain.stats().missing, 0);
    }
}

#[test]
fn libretro_a_bad_image_is_no_absence_when_a_mirror_is_broken() {
    for answer in [
        ResponseTemplate::new(200).set_body_string("not an image"),
        ResponseTemplate::new(400),
    ] {
        let s = Server::start();
        mount_png(&s, THUMBS_MD);
        s.mount(Mock::given(path(format!("{SNES}/M.png").as_str())).respond_with(answer.clone()));
        let mut source = mirrors(&s);
        // The GitHub mirror is broken at the 8th game.
        assert!(!eighth_absence(&s, &mut source).unwrap());
        let mut chain = CoverChain::new(vec![Box::new(source)]);
        let got = chain.fetch(&query("M"));
        assert!(
            matches!(got, Err(AssetError::Inconclusive)),
            "{answer:?}: {got:?}"
        );
        assert_eq!(chain.stats().missing, 0);
    }
}

#[test]
fn libretro_an_error_outweighs_the_bad_image_of_the_other_mirror() {
    for status in [500, 302] {
        let s = Server::start();
        s.mount(
            Mock::given(path(format!("{RAW_SNES}/L.png").as_str()))
                .respond_with(ResponseTemplate::new(200).set_body_string("not an image")),
        );
        s.mount(
            Mock::given(path(format!("{SNES}/L.png").as_str()))
                .respond_with(ResponseTemplate::new(status)),
        );
        let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
        let got = chain.fetch(&query("L"));
        assert!(
            matches!(got, Err(AssetError::Http { status: got }) if got == status),
            "{got:?}"
        );
        assert_eq!(chain.stats().missing, 0);
    }
}

#[test]
fn libretro_never_asks_for_an_empty_name() {
    assert_eq!(raw_names_asked(" (En)", true), ["%20%28En%29.png"]);
}

#[test]
#[ignore = "real network (raw.githubusercontent.com)"]
fn real_raw_mirror_serves_super_mario_world() {
    let strict = HttpClient::new(HttpConfig::default()).unwrap();
    let mut source = LibretroThumbnails::new(strict, LibretroThumbnails::BASE_URL);
    let found = source
        .fetch(&query("Super Mario World (USA)"))
        .unwrap()
        .expect("cover on the GitHub mirror");
    assert_eq!(found.format, ImageFormat::Png);
}

#[test]
fn libretro_all_404_is_source_broken_not_missing() {
    let s = Server::start();
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    let mut results = Vec::new();
    for n in 0..12 {
        results.push(chain.fetch(&titled(n)));
    }
    // Under the threshold a 404 is a plain absence; from the 8th on nothing is conclusive.
    assert!(results[..7].iter().all(|r| matches!(r, Ok(None))));
    assert!(
        results[7..]
            .iter()
            .all(|r| matches!(r, Err(AssetError::SourceBroken)))
    );
    let stats = chain.stats();
    assert_eq!((stats.missing, stats.errors, stats.found), (7, 0, 0));
    assert!(stats.source_broken);
    // The three witnesses of each mirror were missing too; broken sources are then skipped.
    for witness in [WITNESS_MD, WITNESS_NES, WITNESS_GB] {
        assert_eq!(s.hits(&raw_witness(witness)), 1);
    }
    for witness in [THUMBS_MD, THUMBS_NES, THUMBS_GB] {
        assert_eq!(s.hits(witness), 1);
    }
    assert_eq!(s.paths().len(), 22);
    chain.reset();
    assert!(!chain.stats().source_broken);
    assert!(matches!(chain.fetch(&titled(99)), Ok(None)));
}

#[test]
fn libretro_unidentified_404_never_count_towards_broken() {
    let s = Server::start();
    s.mount(
        Mock::given(path(format!("{RAW_SNES}/Good.png").as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    for n in 0..20 {
        assert!(matches!(chain.fetch(&unidentified(n)), Ok(None)));
    }
    // Never counted: no witness asked.
    assert_eq!(s.paths().len(), 40);
    assert!(matches!(chain.fetch(&query("Good")), Ok(Some(_))));
    assert!(!chain.stats().source_broken);
}

#[test]
fn libretro_a_success_resets_the_404_counter() {
    let s = Server::start();
    s.mount(
        Mock::given(path(format!("{RAW_SNES}/Good.png").as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    // The fallback, never successful, must stay healthy: broken, it would call for a proof of the GitHub mirror.
    mount_png(&s, THUMBS_MD);
    let mut source = mirrors(&s);
    for round in 0..3 {
        for n in 0..7 {
            assert_eq!(source.fetch(&titled(round * 10 + n)).unwrap(), None);
        }
        assert!(source.fetch(&query("Good")).unwrap().is_some());
    }
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 0);
}

// Arcade games: the box, else the title screen (design v8.5 section 10).

fn arcade_query(title: &str) -> CoverQuery {
    CoverQuery {
        database: "MAME".into(),
        screenscraper_system: None,
        igdb_platform: None,
        title_screen: true,
        ..query(title)
    }
}

/// The names asked for `Tanks (World) (Rev B)`, box then title screen, on the GitHub mirror then on the other one.
const ARCADE_NAMES: [&str; 8] = [
    "/raw/MAME/master/Named_Boxarts/Tanks%20%28World%29%20%28Rev%20B%29.png",
    "/MAME/Named_Boxarts/Tanks%20%28World%29%20%28Rev%20B%29.png",
    "/raw/MAME/master/Named_Boxarts/Tanks%20%28World%29.png",
    "/MAME/Named_Boxarts/Tanks%20%28World%29.png",
    "/raw/MAME/master/Named_Titles/Tanks%20%28World%29%20%28Rev%20B%29.png",
    "/MAME/Named_Titles/Tanks%20%28World%29%20%28Rev%20B%29.png",
    "/raw/MAME/master/Named_Titles/Tanks%20%28World%29.png",
    "/MAME/Named_Titles/Tanks%20%28World%29.png",
];

#[test]
fn the_title_screen_is_asked_after_every_box_on_both_mirrors() {
    let title = "Tanks (World) (Rev B)";
    // Neither: absent only once everything was asked.
    let s = Server::start();
    assert_eq!(mirrors(&s).fetch(&arcade_query(title)).unwrap(), None);
    assert_eq!(s.paths(), ARCADE_NAMES);
    // The title screen, under the shorter name of the second mirror.
    let s = Server::start();
    mount_png(&s, ARCADE_NAMES[7]);
    let found = mirrors(&s).fetch(&arcade_query(title)).unwrap().unwrap();
    assert_eq!(found.bytes, png());
    assert_eq!(s.paths(), ARCADE_NAMES);
    // A box found: no title screen asked.
    let s = Server::start();
    mount_png(&s, ARCADE_NAMES[3]);
    mount_png(&s, ARCADE_NAMES[4]);
    assert!(mirrors(&s).fetch(&arcade_query(title)).unwrap().is_some());
    assert_eq!(s.paths(), ARCADE_NAMES[..4]);
    // Any other system never asks for it.
    let s = Server::start();
    mount_png(&s, ARCADE_NAMES[4]);
    let other = CoverQuery {
        title_screen: false,
        ..arcade_query(title)
    };
    assert_eq!(mirrors(&s).fetch(&other).unwrap(), None);
    assert_eq!(s.paths(), ARCADE_NAMES[..4]);
}

#[test]
fn a_breakdown_during_the_title_screens_concludes_nothing() {
    let s = Server::start();
    for route in [ARCADE_NAMES[4], ARCADE_NAMES[5]] {
        s.mount(Mock::given(path(route)).respond_with(ResponseTemplate::new(503)));
    }
    let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
    assert!(chain.fetch(&arcade_query("Tanks (World) (Rev B)")).is_err());
    assert_eq!(chain.stats().missing, 0);
    assert_eq!(s.paths(), ARCADE_NAMES[..6]);
}

/// The box may be on the mirror that is down: a title screen kept now would hide it for good.
#[test]
fn a_breakdown_during_the_boxes_asks_for_no_title_screen() {
    for down in [0, 1] {
        let s = Server::start();
        s.mount(Mock::given(path(ARCADE_NAMES[down])).respond_with(ResponseTemplate::new(503)));
        mount_png(&s, ARCADE_NAMES[4]);
        mount_png(&s, ARCADE_NAMES[5]);
        let mut chain = CoverChain::new(vec![Box::new(mirrors(&s))]);
        assert!(chain.fetch(&arcade_query("Tanks (World) (Rev B)")).is_err());
        assert_eq!(chain.stats().missing, 0);
        let asked = [ARCADE_NAMES[0], ARCADE_NAMES[1], ARCADE_NAMES[3 - down]];
        assert_eq!(s.paths(), asked);
    }
}

/// 4 answers 404 per mirror and per game, but one absence: the witnesses are asked at the 8th game.
#[test]
fn a_game_without_box_nor_title_screen_is_one_absence() {
    let s = Server::start();
    mount_witnesses(&s);
    let mut source = mirrors(&s);
    for n in 0..7 {
        let query = arcade_query(&format!("Game {n} (Rev B)"));
        assert_eq!(source.fetch(&query).unwrap(), None);
    }
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 0);
    assert_eq!(source.fetch(&arcade_query("Game 7")).unwrap(), None);
    assert_eq!(s.hits(&raw_witness(WITNESS_MD)), 1);
}

// ----------------------------------------------------------------------------------------------------------------
// ScreenScraper

fn ss_credentials() -> ScreenScraperCredentials {
    ScreenScraperCredentials {
        dev_id: "devid".into(),
        dev_password: Secret::new(DEV_PASSWORD),
        user: "someone".into(),
        password: Secret::new(USER_PASSWORD),
    }
}

fn ss(s: &Server) -> ScreenScraperSource {
    ScreenScraperSource::new(client(), ss_credentials(), &format!("{}/api2/", s.uri()))
}

#[test]
fn screenscraper_picks_world_box() {
    let s = Server::start();
    s.mount(
        Mock::given(method("GET"))
            .and(path("/api2/jeuInfos.php"))
            .and(query_param("devpassword", DEV_PASSWORD))
            .and(query_param("sspassword", USER_PASSWORD))
            .and(query_param("softname", "emu-rust"))
            .and(query_param("systemeid", "4"))
            .and(query_param("crc", "DEADBEEF"))
            .and(query_param(
                "sha1",
                "1111111111111111111111111111111111111111",
            ))
            .and(query_param("romtaille", "524288"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(s.json("screenscraper/jeuInfos.json")),
            ),
    );
    s.mount(
        Mock::given(path("/ss/media/box-2D-wor.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    let found = ss(&s).fetch(&query("Fictional Quest")).unwrap().unwrap();
    assert_eq!(found.source, CoverSourceKind::ScreenScraper);
    assert_eq!(s.hits("/ss/media/box-2D-wor.png"), 1);
    assert_no_secret("");
}

#[test]
fn screenscraper_region_fallback_and_no_box() {
    let s = Server::start();
    s.mount(
        Mock::given(path("/api2/jeuInfos.php"))
            .and(query_param("romnom", "UsJp.sfc"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(s.json("screenscraper/jeuInfos-regions-us-jp.json")),
            ),
    );
    s.mount(
        Mock::given(path("/api2/jeuInfos.php"))
            .and(query_param("romnom", "NoBox.sfc"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(s.json("screenscraper/jeuInfos-no-box.json")),
            ),
    );
    s.mount(
        Mock::given(path("/ss/media/box-2D-us.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    let mut source = ss(&s);
    assert!(source.fetch(&query("UsJp")).unwrap().is_some());
    assert_eq!(s.hits("/ss/media/box-2D-us.png"), 1);
    assert_eq!(s.hits("/ss/media/box-2D-jp.png"), 0);
    assert_eq!(source.fetch(&query("NoBox")).unwrap(), None);
    // Not found by the API.
    assert_eq!(source.fetch(&query("Unknown")).unwrap(), None);
}

#[test]
fn screenscraper_media_on_foreign_host_is_ignored() {
    let s = Server::start();
    let json = s
        .json("screenscraper/jeuInfos.json")
        .replace(&s.uri(), "https://evil.example");
    s.mount(
        Mock::given(path("/api2/jeuInfos.php"))
            .respond_with(ResponseTemplate::new(200).set_body_string(json)),
    );
    assert_eq!(ss(&s).fetch(&query("x")).unwrap(), None);
}

#[test]
fn screenscraper_errors_without_secrets() {
    for (status, quota) in [
        (401, false),
        (403, false),
        (429, true),
        (430, true),
        (431, true),
    ] {
        let s = Server::start();
        s.mount(Mock::given(path("/api2/jeuInfos.php")).respond_with(
            ResponseTemplate::new(status).set_body_string(format!("echo {DEV_PASSWORD}")),
        ));
        let err = ss(&s).fetch(&query("x")).unwrap_err();
        if quota {
            assert!(matches!(err, AssetError::Quota { .. }), "{status}");
        } else {
            assert!(matches!(err, AssetError::Unauthorized), "{status}");
        }
        assert_no_secret(&format!("{err} {err:?}"));
    }
    // Broken JSON, transport error.
    let s = Server::start();
    s.mount(Mock::given(path("/api2/jeuInfos.php")).respond_with(
        ResponseTemplate::new(200).set_body_string(format!("{{\"x\": \"{USER_PASSWORD}")),
    ));
    let err = ss(&s).fetch(&query("x")).unwrap_err();
    assert!(matches!(err, AssetError::InvalidResponse(_)));
    assert_no_secret(&format!("{err} {err:?}"));
    let dead = ScreenScraperSource::new(client(), ss_credentials(), "http://127.0.0.1:1/api2/");
    let err = CoverChain::new(vec![Box::new(dead)])
        .fetch(&query("x"))
        .unwrap_err();
    assert!(matches!(err, AssetError::Network(_)));
    assert_no_secret(&format!("{err} {err:?}"));
}

#[test]
fn screenscraper_media_errors_do_not_disable_the_source() {
    let s = Server::start();
    s.mount(Mock::given(path("/api2/jeuInfos.php")).respond_with(
        ResponseTemplate::new(200).set_body_string(s.json("screenscraper/jeuInfos.json")),
    ));
    s.mount(
        Mock::given(path("/ss/media/box-2D-wor.png")).respond_with(
            ResponseTemplate::new(403).set_body_string(format!("echo {DEV_PASSWORD}")),
        ),
    );
    let mut chain = CoverChain::new(vec![Box::new(ss(&s))]);
    // Absent (conclusive), and the source stays active for the next game.
    assert_eq!(chain.fetch(&query("a")).unwrap(), None);
    assert_eq!(chain.fetch(&query("b")).unwrap(), None);
    assert_eq!(s.hits("/api2/jeuInfos.php"), 2);
    assert_eq!(s.hits("/ss/media/box-2D-wor.png"), 2);
    assert_no_secret("");
}

#[test]
fn screenscraper_429_is_a_short_pause() {
    let s = Server::start();
    s.mount(Mock::given(path("/api2/jeuInfos.php")).respond_with(ResponseTemplate::new(429)));
    match ss(&s).fetch(&query("x")) {
        Err(AssetError::Quota {
            retry_after: Some(delay),
        }) => assert!(delay <= Duration::from_secs(60), "{delay:?}"),
        other => panic!("{other:?}"),
    }
    // 430 (daily quota) still cuts the source for the session.
    let s = Server::start();
    s.mount(Mock::given(path("/api2/jeuInfos.php")).respond_with(ResponseTemplate::new(430)));
    assert!(matches!(
        ss(&s).fetch(&query("x")),
        Err(AssetError::Quota { retry_after: None })
    ));
}

#[test]
fn screenscraper_incomplete_credentials_are_refused_locally() {
    let s = Server::start();
    let mut creds = ss_credentials();
    creds.dev_password = Secret::default();
    let mut source = ScreenScraperSource::new(client(), creds, &s.uri());
    assert!(matches!(
        source.fetch(&query("x")),
        Err(AssetError::Unauthorized)
    ));
    assert_eq!(s.hits("/jeuInfos.php"), 0);
}

// ----------------------------------------------------------------------------------------------------------------
// IGDB

fn igdb(s: &Server) -> IgdbSource {
    IgdbSource::new(
        client(),
        IgdbCredentials {
            client_id: "cid".into(),
            client_secret: Secret::new(IGDB_SECRET),
        },
        &format!("{}/oauth2/token", s.uri()),
        &format!("{}/v4/", s.uri()),
        &format!("{}/img/", s.uri()),
    )
}

fn mount_token(s: &Server) {
    s.mount(
        Mock::given(method("POST"))
            .and(path("/oauth2/token"))
            .and(body_string_contains(IGDB_SECRET))
            .and(body_string_contains("grant_type=client_credentials"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(fixture("igdb/token.json"))),
    );
}

#[test]
fn igdb_token_search_and_image() {
    let s = Server::start();
    mount_token(&s);
    s.mount(
        Mock::given(method("POST"))
            .and(path("/v4/games"))
            .and(header("Client-ID", "cid"))
            .and(header(
                "Authorization",
                format!("Bearer {FIXTURE_TOKEN}").as_str(),
            ))
            .and(body_string_contains("search \"Fictional Quest II\""))
            .and(body_string_contains("where platforms = (19)"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(fixture("igdb/games.json"))),
    );
    s.mount(
        Mock::given(path("/img/fxcover02.jpg"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    let mut source = igdb(&s);
    let started = Instant::now();
    // Exact name preferred over the first result.
    let found = source
        .fetch(&query("Fictional Quest II (USA)"))
        .unwrap()
        .unwrap();
    assert_eq!(found.source, CoverSourceKind::Igdb);
    assert_eq!(
        found.format,
        ImageFormat::Png,
        "format from the bytes, not the URL"
    );
    assert!(
        source
            .fetch(&query("Fictional Quest II"))
            .unwrap()
            .is_some()
    );
    assert_eq!(s.hits("/oauth2/token"), 1, "token kept in memory");
    // 5 requests at ≤ 4/s.
    assert!(started.elapsed() >= Duration::from_millis(1000));
    assert_no_secret("");
}

#[test]
fn igdb_401_renews_once_then_stops() {
    let s = Server::start();
    mount_token(&s);
    s.mount(Mock::given(path("/v4/games")).respond_with(ResponseTemplate::new(401)));
    let err = igdb(&s).fetch(&query("x")).unwrap_err();
    assert!(matches!(err, AssetError::Unauthorized));
    assert_eq!(s.hits("/oauth2/token"), 2);
    assert_eq!(s.hits("/v4/games"), 2);
    assert_no_secret(&format!("{err:?}"));

    let s = Server::start();
    s.mount(Mock::given(path("/oauth2/token")).respond_with(ResponseTemplate::new(400)));
    assert!(matches!(
        igdb(&s).fetch(&query("x")),
        Err(AssetError::Unauthorized)
    ));
}

#[test]
fn igdb_429_retry_after_suspends_the_source() {
    let s = Server::start();
    mount_token(&s);
    s.mount(
        Mock::given(path("/v4/games"))
            .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "7"))
            .up_to_n_times(1),
    );
    s.mount(
        Mock::given(path("/v4/games"))
            .respond_with(ResponseTemplate::new(200).set_body_string("[]")),
    );
    let mut source = igdb(&s);
    match source.fetch(&query("x")) {
        Err(AssetError::Quota { retry_after }) => {
            assert_eq!(retry_after, Some(Duration::from_secs(7)))
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(source.fetch(&query("x")).unwrap(), None);

    let mut chain = CoverChain::new(vec![Box::new(igdb(&s))]);
    assert_eq!(chain.fetch(&query("x")).unwrap(), None);
}

// ----------------------------------------------------------------------------------------------------------------
// Chain over real sources

#[test]
fn chain_libretro_then_screenscraper() {
    let s = Server::start();
    s.mount(Mock::given(path("/api2/jeuInfos.php")).respond_with(
        ResponseTemplate::new(200).set_body_string(s.json("screenscraper/jeuInfos.json")),
    ));
    s.mount(
        Mock::given(path("/ss/media/box-2D-wor.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png())),
    );
    let mut chain = CoverChain::new(vec![
        Box::new(LibretroThumbnails::with_bases(
            client(),
            &format!("{}/raw/", s.uri()),
            &format!("{}/thumbs/", s.uri()),
        )),
        Box::new(ss(&s)),
    ]);
    let found = chain.fetch(&query("Fictional Quest")).unwrap().unwrap();
    assert_eq!(found.source, CoverSourceKind::ScreenScraper);
    assert_no_secret("");
}

// ----------------------------------------------------------------------------------------------------------------
// DAT

const DAT_PATH: &str = "/no-intro/Nintendo%20-%20Game%20Boy.dat";

#[test]
fn dat_download_etag_and_not_modified() {
    let s = Server::start();
    let sample = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/data/dat/sample.dat"
    ))
    .unwrap();
    s.mount(
        Mock::given(path(DAT_PATH))
            .and(header("If-None-Match", "\"v1\""))
            .respond_with(ResponseTemplate::new(304)),
    );
    s.mount(
        Mock::given(path(DAT_PATH)).respond_with(
            ResponseTemplate::new(200)
                .insert_header("ETag", "\"v1\"")
                .set_body_bytes(sample.clone()),
        ),
    );
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("database/no-intro/Nintendo - Game Boy.dat");
    let url = dat_url(&format!("{}/no-intro/", s.uri()), "Nintendo - Game Boy");
    let first = download_dat(&client(), &url, &dest, None).unwrap();
    assert_eq!(
        first,
        DatDownload::Updated {
            etag: Some("\"v1\"".into()),
            bytes: sample.len() as u64
        }
    );
    assert_eq!(std::fs::read(&dest).unwrap(), sample);

    std::fs::write(&dest, b"local").unwrap();
    assert_eq!(
        download_dat(&client(), &url, &dest, Some("\"v1\"")).unwrap(),
        DatDownload::NotModified
    );
    assert_eq!(std::fs::read(&dest).unwrap(), b"local");
    assert_no_temp(dest.parent().unwrap());

    // ETag of a file that no longer exists: ignored, the DAT is downloaded again.
    std::fs::remove_file(&dest).unwrap();
    assert!(matches!(
        download_dat(&client(), &url, &dest, Some("\"v1\"")).unwrap(),
        DatDownload::Updated { .. }
    ));
    assert_eq!(std::fs::read(&dest).unwrap(), sample);
}

#[test]
fn dat_errors_leave_dest_untouched() {
    let s = Server::start();
    s.mount(
        Mock::given(path("/big.dat")).respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(vec![b'x'; emu_assets::MAX_DAT_BYTES as usize + 1]),
        ),
    );
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("x.dat");
    std::fs::write(&dest, b"old").unwrap();
    let err = download_dat(&client(), &format!("{}/big.dat", s.uri()), &dest, None).unwrap_err();
    assert!(matches!(err, AssetError::TooLarge { .. }));
    let err = download_dat(
        &client(),
        &format!("{}/missing.dat", s.uri()),
        &dest,
        Some("e"),
    )
    .unwrap_err();
    assert!(matches!(err, AssetError::Http { status: 404 }));
    assert_eq!(std::fs::read(&dest).unwrap(), b"old");
    assert_no_temp(dir.path());
    let strict = HttpClient::new(HttpConfig::default()).unwrap();
    assert!(matches!(
        download_dat(&strict, "http://example.invalid/x.dat", &dest, None),
        Err(AssetError::UrlRefused)
    ));
}

fn assert_no_temp(dir: &Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(!name.to_string_lossy().contains(".tmp-"), "{name:?}");
    }
}
