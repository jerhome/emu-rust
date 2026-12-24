//! Campaign of damaged `.7z` archives (ADR 0027): every case goes through the listing, the scan and the three
//! preparations of a launch (cartridge, floppies, DOS copy). It fails if a panic leaves the library, if the process
//! dies, if a case takes too long, or if anything is written outside the folders given to the library.
//!
//! `cargo test --release -p emu-ui --test archive_campaign -- --ignored --nocapture`
//!
//! - `EMU_FUZZ_FIRST`: first seed (default 0); a case is entirely decided by its seed;
//! - `EMU_FUZZ_CASES`: number of cases (default 4000);
//! - `EMU_FUZZ_SECONDS`: stop after that long instead (then `EMU_FUZZ_CASES` is a ceiling, default none);
//! - `EMU_FUZZ_WORKERS`: child processes (default 2).
//!
//! The cases run in child processes, this test binary again: a panic inside bzip2 aborts, whatever `catch_unwind`
//! does. To replay one: `EMU_FUZZ_FIRST=<seed> EMU_FUZZ_CASES=1 EMU_FUZZ_WORKERS=1`.

#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emu_library::{Library, ScanOptions};
use emu_runtime::{
    ContentSpec, GameIdentity, MediaPolicy, MediaRules, MediaSet, PrepareOptions, RuntimeError,
    UnprotectedCopy, prepare_launch,
};
use sevenz::{Folder, Method, RawArchive, Rng};
use test_dir::{TestDir, tmp_vars};

const TEST: &str = "damaged_archives_campaign";
const CORE: &str = "campaign_core";
/// Longest time one case (five operations) may take; the listing alone is bounded at 10 s by the product.
const CASE_LIMIT: Duration = Duration::from_secs(30);
/// Without a new case for that long, the child is killed.
const STUCK: Duration = Duration::from_secs(90);

/// Set for a child only: its folder, and its place among the workers.
const CHILD: &str = "EMU_FUZZ_CHILD";
const WORKER: &str = "EMU_FUZZ_WORKER";

// What a child leaves in its folder for the parent: the seed it is running, its output, and its report.
const STATE_FILE: &str = "state";
const LOG_FILE: &str = "log";
const REPORT_FILE: &str = "report";
// First field of a line of the report; the fields are separated by tabs.
const SUM: &str = "sum";
const MAX: &str = "max";
const FAILURE: &str = "failure";
const NOTE: &str = "note";
const PANIC: &str = "panic";
/// Key of the count of cases run.
const CASES_KEY: &str = "cases";

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok().map(|v| v.parse().unwrap())
}

struct Plan {
    first: u64,
    cases: u64,
    seconds: Option<u64>,
    workers: u64,
}

impl Plan {
    fn from_env() -> Self {
        let seconds = env_number("EMU_FUZZ_SECONDS");
        let default_cases = if seconds.is_some() { u64::MAX } else { 4000 };
        Self {
            first: env_number("EMU_FUZZ_FIRST").unwrap_or(0),
            cases: env_number("EMU_FUZZ_CASES").unwrap_or(default_cases),
            seconds,
            workers: env_number("EMU_FUZZ_WORKERS").unwrap_or(2).max(1),
        }
    }
}

#[test]
#[ignore = "campaign, minutes to hours; see the head of the file"]
fn damaged_archives_campaign() {
    let plan = Plan::from_env();
    match std::env::var_os(CHILD) {
        Some(dir) => child(Path::new(&dir), &plan),
        None => parent(&plan),
    }
}

// ------------------------------------------------------------------------------------------------------------ parent

/// A child process, as the parent follows it.
struct Worker {
    dir: PathBuf,
    process: Child,
    /// Last content of its state file, and since when it has not changed.
    seed: String,
    since: Instant,
    /// Set once the process has ended: empty if it ran to its end.
    end: Option<String>,
}

fn parent(plan: &Plan) {
    let root = TestDir::new();
    println!(
        "first seed {}, cases {}, seconds {:?}, workers {}",
        plan.first, plan.cases, plan.seconds, plan.workers
    );
    let start = Instant::now();
    let mut children: Vec<Worker> = (0..plan.workers)
        .map(|worker| {
            let dir = root.path().join(format!("w{worker}"));
            let tmp = dir.join("box").join("a").join("b").join("tmp");
            fs::create_dir_all(&tmp).unwrap();
            let log = fs::File::create(dir.join(LOG_FILE)).unwrap();
            let process = Command::new(std::env::current_exe().unwrap())
                .args([TEST, "--exact", "--ignored", "--nocapture"])
                .current_dir(dir.join("box"))
                .env(CHILD, &dir)
                .env(WORKER, worker.to_string())
                .envs(tmp_vars(&tmp))
                .stdin(Stdio::null())
                .stdout(log.try_clone().unwrap())
                .stderr(log)
                .spawn()
                .unwrap();
            Worker {
                dir,
                process,
                seed: String::new(),
                since: Instant::now(),
                end: None,
            }
        })
        .collect();
    let mut told = Instant::now();
    while children.iter().any(|c| c.end.is_none()) {
        for worker in &mut children {
            if worker.end.is_some() {
                continue;
            }
            if let Some(status) = worker.process.try_wait().unwrap() {
                worker.end = Some(if status.success() {
                    String::new()
                } else {
                    status.to_string()
                });
                continue;
            }
            let state = fs::read_to_string(worker.dir.join(STATE_FILE)).unwrap_or_default();
            if state != worker.seed {
                (worker.seed, worker.since) = (state, Instant::now());
            } else if worker.since.elapsed() > STUCK {
                worker.process.kill().unwrap();
                worker.process.wait().unwrap();
                worker.end = Some("stuck".into());
            }
        }
        if told.elapsed() > Duration::from_secs(60) {
            told = Instant::now();
            let seeds: Vec<_> = children.iter().map(|c| c.seed.clone()).collect();
            println!("{:?}: running seeds {seeds:?}", start.elapsed());
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    let mut sums: BTreeMap<String, u64> = BTreeMap::new();
    let mut maxima: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut failures = Vec::new();
    for Worker { dir, end, .. } in &children {
        let seed = fs::read_to_string(dir.join(STATE_FILE)).unwrap_or_default();
        let end = end.as_deref().unwrap_or_default();
        if !end.is_empty() {
            let log = fs::read_to_string(dir.join(LOG_FILE)).unwrap_or_default();
            let tail: Vec<_> = log.lines().rev().take(30).collect();
            failures.push(format!("seed {seed}: {end}\n{tail:#?}"));
        }
        for line in fs::read_to_string(dir.join(REPORT_FILE))
            .unwrap_or_default()
            .lines()
        {
            let fields: Vec<_> = line.split('\t').collect();
            match fields[..] {
                [SUM, key, n] => *sums.entry(key.into()).or_default() += n.parse::<u64>().unwrap(),
                [MAX, key, value, seed] => {
                    let value = (value.parse().unwrap(), seed.parse().unwrap());
                    let slot = maxima.entry(key.into()).or_default();
                    *slot = (*slot).max(value);
                }
                [FAILURE, text] => failures.push(text.into()),
                [NOTE, text] => println!("note: {text}"),
                [PANIC, text] => println!("panic caught inside the library: {text}"),
                _ => panic!("report line: {line}"),
            }
        }
    }
    println!("done in {:?}", start.elapsed());
    for (key, n) in &sums {
        println!("{n:>9}  {key}");
    }
    for (key, (value, seed)) in &maxima {
        println!("max {key}: {value} (seed {seed})");
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(sums.get(CASES_KEY).copied().unwrap_or(0) > 0, "no case ran");
}

// ------------------------------------------------------------------------------------------------------------- child

static PANICS: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Report {
    sums: BTreeMap<String, u64>,
    maxima: BTreeMap<String, (u64, u64)>,
    lines: Vec<String>,
}

impl Report {
    fn count(&mut self, key: impl Into<String>) {
        *self.sums.entry(key.into()).or_default() += 1;
    }

    fn max(&mut self, key: &str, value: u64, seed: u64) {
        let slot = self.maxima.entry(key.into()).or_default();
        *slot = (*slot).max((value, seed));
    }

    fn failure(&mut self, text: String) {
        println!("FAILURE {text}");
        if self.lines.len() < 40 {
            self.lines
                .push(format!("{FAILURE}\t{}", text.replace(['\n', '\t'], " ")));
        }
    }

    fn save(&self, path: &Path) {
        let mut out = String::new();
        for (key, n) in &self.sums {
            out += &format!("{SUM}\t{key}\t{n}\n");
        }
        for (key, (value, seed)) in &self.maxima {
            out += &format!("{MAX}\t{key}\t{value}\t{seed}\n");
        }
        for line in &self.lines {
            out += line;
            out.push('\n');
        }
        fs::write(path, out).unwrap();
    }
}

fn child(dir: &Path, plan: &Plan) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        PANICS.fetch_add(1, Ordering::SeqCst);
        previous(info);
    }));
    let worker = env_number(WORKER).unwrap();
    // Everything the library may write is under `base`; anything else under `sandbox` is an escape.
    let sandbox = dir.join("box");
    let base = sandbox.join("a").join("b");
    let sources = sources(&sandbox);
    let mut report = Report::default();
    let start = Instant::now();
    let mut index = worker;
    let mut saved = Instant::now();
    while index < plan.cases
        && plan
            .seconds
            .is_none_or(|s| start.elapsed() < Duration::from_secs(s))
    {
        let seed = plan.first + index;
        fs::write(dir.join(STATE_FILE), seed.to_string()).unwrap();
        run_case(seed, &sources, &sandbox, &base, &mut report);
        index += plan.workers;
        if saved.elapsed() > Duration::from_secs(2) {
            saved = Instant::now();
            report.save(&dir.join(REPORT_FILE));
        }
    }
    #[cfg(target_os = "linux")]
    if let Some(kib) = fs::read_to_string("/proc/self/status").ok().and_then(|s| {
        let line = s.lines().find(|l| l.starts_with("VmHWM:"))?;
        line.split_whitespace().nth(1)?.parse().ok()
    }) {
        report.max("resident memory of a worker, KiB", kib, 0);
    }
    report.save(&dir.join(REPORT_FILE));
}

fn run_case(seed: u64, sources: &[Source], sandbox: &Path, base: &Path, report: &mut Report) {
    let mut rng = Rng::new(seed);
    let (kind, bytes) = damage(seed, sources, &mut rng);
    let input = base.join("in");
    reset(&input);
    let path = input.join("Game.7z");
    fs::write(&path, &bytes).unwrap();
    report.count(CASES_KEY);
    report.count(format!("case: {kind}"));
    let panics = PANICS.load(Ordering::SeqCst);
    let start = Instant::now();

    step(report, seed, "listing", |report| {
        let listed = emu_library::archive::list_entries(&path);
        report.count(match &listed {
            Ok(_) => "listing: read".to_owned(),
            Err(e) => format!("listing refused: {}", variant(e)),
        });
        let _ = emu_library::archive::list_extensions(&path);
    });
    check(report, seed, "listing", sandbox, base);

    step(report, seed, "scan", |report| {
        let mut lib = Library::open_in_memory().unwrap();
        let options = ScanOptions {
            roots: vec![input.clone()],
            ..ScanOptions::default()
        };
        match lib.scan(&options, &AtomicBool::new(false), &mut |_| {}) {
            Ok(scan) => {
                if scan.added > 0 {
                    report.count("scan: game listed");
                } else if scan.errors.is_empty() {
                    report.count("scan: no game, no message");
                    if report.sums["scan: no game, no message"] <= 3 {
                        report.lines.push(format!(
                            "{NOTE}\tseed {seed}: scan: no game, no message, entries {}",
                            described(&path)
                        ));
                    }
                }
                for (_, message) in &scan.errors {
                    report.count(format!("scan refused: {}", normalised(message)));
                }
            }
            Err(e) => report.failure(format!("seed {seed}: the whole scan failed: {e}")),
        }
    });
    check(report, seed, "scan", sandbox, base);

    let media = ContentSpec::Media {
        set: MediaSet {
            name: "Game".into(),
            images: vec![path.clone()],
            playlist: None,
            launch: None,
        },
        rules: MediaRules::new(MediaPolicy::WorkingCopy),
    };
    let dos = ContentSpec::ZipCopy {
        archive: path.clone(),
    };
    let launches: [(&str, ContentSpec, &[&str]); 3] = [
        (
            "cartridge",
            ContentSpec::File(path.clone()),
            &["bin", "nes", "exe"],
        ),
        ("floppies", media, &["adf", "bin", "m3u"]),
        ("DOS copy", dos, &["zip", "exe", "com", "bat"]),
    ];
    for (name, spec, extensions) in launches {
        step(report, seed, name, |report| {
            let options = PrepareOptions {
                save_dir: base.join("saves"),
                cache_dir: base.join("cache"),
                state_dir: base.join("states"),
                archive_cache_bytes: u64::MAX,
                unprotected: UnprotectedCopy::Refuse,
                decode_gate: Arc::new(Mutex::new(())),
            };
            let identity = GameIdentity::legacy("Game", &options.save_dir.join(CORE));
            let extensions: Vec<String> = extensions.iter().map(|e| (*e).to_owned()).collect();
            let result = prepare_launch(
                CORE,
                spec,
                &identity,
                &extensions,
                &options,
                &mut |_| {},
                &AtomicBool::new(false),
            );
            match result {
                Ok(prepared) => {
                    report.count(format!("{name}: prepared"));
                    drop(prepared);
                }
                Err(RuntimeError::Extraction { source, .. }) => {
                    report.count(format!("{name} refused: {}", variant(&source)));
                    if let Some(left) = leftover(base) {
                        report
                            .failure(format!("seed {seed}: {name}: left after refusal: {left:?}"));
                    }
                }
                Err(e) => report.count(format!("{name} refused: {}", variant(&e))),
            }
        });
        check(report, seed, name, sandbox, base);
        let tmp = base.join("tmp");
        if fs::read_dir(&tmp).unwrap().next().is_some() {
            report.failure(format!("seed {seed}: {name}: temporary folder left"));
        }
        for folder in ["saves", "cache", "tmp"] {
            reset(&base.join(folder));
        }
    }

    let elapsed = start.elapsed();
    report.max("case, ms", elapsed.as_millis() as u64, seed);
    if elapsed > CASE_LIMIT {
        report.failure(format!("seed {seed} ({kind}): {elapsed:?}"));
    }
    let caught = PANICS.load(Ordering::SeqCst) - panics;
    if caught > 0 {
        report.count("cases with a panic");
        if report.lines.len() < 60 {
            report
                .lines
                .push(format!("{PANIC}\tseed {seed} ({kind}), {caught} panic(s)"));
        }
    }
}

/// One operation; a panic that reaches here has left the library.
fn step(report: &mut Report, seed: u64, name: &str, f: impl FnOnce(&mut Report)) {
    let start = Instant::now();
    if catch_unwind(AssertUnwindSafe(|| f(report))).is_err() {
        report.failure(format!("seed {seed}: {name}: a panic left the library"));
    }
    report.max(
        &format!("{name}, ms"),
        start.elapsed().as_millis() as u64,
        seed,
    );
}

fn reset(dir: &Path) {
    if dir.exists() {
        fs::remove_dir_all(dir).unwrap();
    }
    fs::create_dir_all(dir).unwrap();
}

/// Name, size and kind of the first entries, for the log.
fn described(path: &Path) -> String {
    let entries = match emu_library::archive::list_entries(path) {
        Ok(entries) => entries,
        Err(e) => {
            let len = fs::metadata(path).map_or(0, |m| m.len());
            return format!("unreadable ({e:?}), file of {len} bytes");
        }
    };
    let shown: Vec<_> = entries
        .iter()
        .take(6)
        .map(|e| {
            let name: String = e.name.chars().take(30).collect();
            format!("({name:?}, {}, file {}, {:?})", e.size, e.is_file, e.access)
        })
        .collect();
    format!("{}: {}", entries.len(), shown.join(" "))
}

/// Name of the variant of an error.
fn variant(error: &impl std::fmt::Debug) -> String {
    let text = format!("{error:?}");
    text.split(['(', ' ', '{']).next().unwrap().to_owned()
}

fn normalised(message: &str) -> String {
    let mut out = String::new();
    for c in message.chars().take(90) {
        let c = if c.is_ascii_digit() { 'N' } else { c };
        if !(c == 'N' && out.ends_with('N')) && !c.is_control() {
            out.push(c);
        }
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<(PathBuf, fs::Metadata)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            walk(&path, out);
        }
        out.push((path, meta));
    }
}

/// Nothing outside the folders of the library, no link, nothing foreign in the temporary directory.
fn check(report: &mut Report, seed: u64, name: &str, sandbox: &Path, base: &Path) {
    let allowed: Vec<PathBuf> = ["in", "saves", "cache", "states", "tmp"]
        .iter()
        .map(|f| base.join(f))
        .collect();
    let core = [base.join("saves").join(CORE), base.join("cache").join(CORE)];
    let mut all = Vec::new();
    walk(sandbox, &mut all);
    for (path, meta) in all {
        let inside = allowed.iter().any(|a| path.starts_with(a))
            || allowed.iter().any(|a| a.starts_with(&path));
        let in_saves = ["saves", "cache"].iter().any(|f| {
            let root = base.join(f);
            path != root && path.starts_with(&root) && !core.iter().any(|c| path.starts_with(c))
        });
        let in_input = path.parent() == Some(&base.join("in")) && !path.ends_with("Game.7z");
        let in_tmp = path.parent() == Some(&base.join("tmp"))
            && !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("emu-rust-content-");
        if !inside || in_saves || in_input || in_tmp || meta.is_symlink() {
            report.failure(format!("seed {seed}: {name}: written outside: {path:?}"));
        }
    }
}

/// A half-written file or folder.
fn leftover(base: &Path) -> Option<PathBuf> {
    let mut all = Vec::new();
    walk(&base.join("saves"), &mut all);
    walk(&base.join("cache"), &mut all);
    walk(&base.join("tmp"), &mut all);
    all.into_iter().map(|(path, _)| path).find(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        // Lock files are kept on purpose.
        !name.ends_with(".lock")
            && (name.contains(".tmp-")
                || name.contains(".new-")
                || path.starts_with(base.join("tmp")))
    })
}

/// The campaign proves nothing if its checks are blind.
#[test]
fn the_checks_see_an_escape_and_a_leftover() {
    let root = TestDir::new();
    let sandbox = root.path().join("box");
    let base = sandbox.join("a").join("b");
    for folder in ["in", "saves", "cache", "tmp"] {
        fs::create_dir_all(base.join(folder)).unwrap();
    }
    let seen = |file: &Path| {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"x").unwrap();
        let mut report = Report::default();
        check(&mut report, 0, "witness", &sandbox, &base);
        fs::remove_file(file).unwrap();
        !report.lines.is_empty()
    };
    assert!(!seen(&base.join("saves").join(CORE).join("disk.adf")));
    assert!(seen(&sandbox.join("escape.bin")));
    assert!(seen(&base.join("escape.bin")));
    assert!(seen(&base.join("saves").join("escape.bin")));
    assert!(seen(&base.join("in").join("escape.bin")));
    assert!(seen(&base.join("tmp").join("escape.bin")));
    assert_eq!(leftover(&base), None);
    let partial = base.join("cache").join(".Game.zip.tmp-1");
    fs::write(&partial, b"x").unwrap();
    assert_eq!(leftover(&base), Some(partial));
}

// ------------------------------------------------------------------------------------------------------------- cases

/// A valid archive, and its hand-built form when there is one.
struct Source {
    bytes: Vec<u8>,
    raw: Option<RawArchive>,
}

/// Half compressible, half noise, so that damage in the data reaches different paths of the decoders.
fn content(len: usize, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        if rng.below(2) == 0 {
            out.extend((0..256).map(|_| rng.next() as u8));
        } else {
            out.extend_from_slice(&b"synthetic content, no game here. ".repeat(8));
        }
    }
    out.truncate(len);
    out
}

fn sources(sandbox: &Path) -> Vec<Source> {
    let mut out: Vec<Source> = sevenz::corpus()
        .into_iter()
        .map(|(_, bytes)| Source { bytes, raw: None })
        .collect();
    let mut nes = b"NES\x1A".to_vec();
    nes.extend_from_slice(&[0; 12]);
    nes.extend(content(16 * 1024, 1));
    let (big, disk_a, disk_b) = (content(300_000, 2), content(40_000, 3), content(40_000, 4));
    let exe = content(20_000, 5);
    let files: [(&str, &[u8]); 6] = [
        ("game.nes", &nes),
        ("dir/game.bin", &big),
        ("Game (Disk 1 of 2).adf", &disk_a),
        ("Game (Disk 2 of 2).adf", &disk_b),
        ("run.exe", &exe),
        ("notes.txt", b"hello"),
    ];
    for method in Method::ALL {
        for solid in [false, true] {
            let bytes = sevenz::write(method, solid, &files, &["dir", "empty"]);
            out.push(Source { bytes, raw: None });
        }
    }
    // Hand-built, one folder per method: sizes, names and coders can be made to lie.
    let mut raws = Vec::new();
    for method in Method::ALL {
        if method == Method::BcjLzma2 {
            continue;
        }
        for data in [&nes, &disk_a] {
            let (coder, packed) = sevenz::compress(method, data);
            let folder = Folder::chain(vec![coder], packed, data.len() as u64, 1);
            let name = if data.starts_with(b"NES") {
                "game.nes"
            } else {
                "game.adf"
            };
            raws.push(RawArchive::single(name, data, folder));
        }
    }
    let absolute = sandbox.join("escape_absolute.bin");
    let long = format!("{}.bin", "n".repeat(300));
    let names = [
        "../../../../escape.bin",
        "a/../../../../escape.adf",
        "a\\..\\..\\..\\escape.exe",
        absolute.to_str().unwrap(),
        "C:\\escape.bin",
        "a/C:escape.bin",
        "..",
        "..bin",
        ".in-use.bin",
        "CON.bin",
        "a.bin/b.bin",
        "a.bin",
        "A.BIN",
        &long,
        "\u{202e}nib.exe",
        "dir/.. /x.adf",
        ".emu-rust-disks.adf",
        "Game.m3u",
    ];
    for (i, name) in names.iter().enumerate() {
        let data = content(100 + i, i as u64);
        raws.push(RawArchive::stored(&[(name, &data)]));
        raws.push(RawArchive::stored(&[("first.bin", &data), (name, &data)]));
    }
    out.extend(raws.into_iter().map(|raw| Source {
        bytes: raw.build(),
        raw: Some(raw),
    }));
    out
}

fn lie(rng: &mut Rng, truth: u64) -> u64 {
    match rng.below(9) {
        0 => 0,
        1 => truth.saturating_sub(1 + rng.below(16) as u64),
        2 => truth + 1 + rng.below(16) as u64,
        3 => truth * 1000 + 1,
        4 => 1 << 31,
        5 => (1 << 32) + rng.below(100) as u64,
        6 => 1 << 40,
        7 => u64::MAX / (1 + rng.below(4) as u64),
        _ => rng.next(),
    }
}

/// The case of `seed`: what was done, and the archive.
fn damage(seed: u64, sources: &[Source], rng: &mut Rng) -> (&'static str, Vec<u8>) {
    let kind = seed % 7;
    let pick = (seed / 7) as usize % sources.len();
    let source = &sources[pick];
    let bytes = &source.bytes;
    match kind {
        0 => (
            "truncated file",
            sevenz::truncated(bytes, rng.below(bytes.len())),
        ),
        1 => ("truncated data, header whole", cut_data(bytes, rng)),
        2 => (
            "header and data bytes changed",
            sevenz::mutated(bytes, seed),
        ),
        3 => ("data bytes changed", sevenz::mutated_data(bytes, seed)),
        4 => {
            let hand: Vec<&RawArchive> = sources.iter().filter_map(|s| s.raw.as_ref()).collect();
            let mut raw = hand[(seed / 7) as usize % hand.len()].clone();
            for _ in 0..1 + rng.below(2) {
                match rng.below(4) {
                    0 => {
                        let i = rng.below(raw.entries.len());
                        raw.entries[i].size = lie(rng, raw.entries[i].size);
                    }
                    1 => {
                        let size = raw.folders[0].sizes[0];
                        raw.folders[0].sizes[0] = lie(rng, size);
                    }
                    2 => {
                        let value = lie(rng, raw.entries[0].size);
                        raw.entries[0].size = value;
                        raw.folders[0].sizes[0] = value;
                    }
                    _ => {
                        let coder = &mut raw.folders[0].coders[0];
                        if coder.props.is_empty() {
                            raw.folders[0].entries += 1 + rng.below(1000);
                        } else {
                            let i = rng.below(coder.props.len());
                            coder.props[i] = rng.next() as u8;
                        }
                    }
                }
            }
            ("lying sizes or coder properties", raw.build())
        }
        5 => {
            let mut out = bytes.clone();
            // The start header and the signature, CRCs left wrong or repaired.
            let at = rng.below(32);
            out[at] = rng.next() as u8;
            if at >= 12 && rng.below(2) == 0 {
                sevenz::repair_crcs(&mut out);
            }
            ("start header changed", out)
        }
        _ => {
            // Valid archives too: hostile names and coders as they are.
            if (seed / 7).is_multiple_of(2) {
                ("unchanged", bytes.clone())
            } else {
                let twice = sevenz::mutated(bytes, seed);
                let again = sevenz::header_range(&twice)
                    .filter(|_| twice.len() > 32)
                    .map(|_| sevenz::mutated(&twice, seed ^ 0xABCD));
                ("changed twice", again.unwrap_or(twice))
            }
        }
    }
}

/// Removes bytes from the end of the packed streams and moves the header accordingly.
fn cut_data(bytes: &[u8], rng: &mut Rng) -> Vec<u8> {
    let header = sevenz::header_range(bytes).unwrap();
    let packed = header.start - sevenz::PACKED_START;
    if packed == 0 {
        return sevenz::truncated(bytes, rng.below(bytes.len()));
    }
    let cut = 1 + rng.below(packed);
    let mut out = bytes[..header.start - cut].to_vec();
    out.extend_from_slice(&bytes[header]);
    out[12..20].copy_from_slice(&((packed - cut) as u64).to_le_bytes());
    sevenz::repair_crcs(&mut out);
    out
}
