//! Damaged `.7z` archives through the scan. Alone in its binary: the panic hook, global, counts the panics that the
//! reader would otherwise hide.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::noise;
use emu_library::Library;

static PANICS: AtomicUsize = AtomicUsize::new(0);

#[test]
fn damaged_archives_neither_panic_nor_stop_the_scan() {
    const SEEDS: u64 = 40;
    let tmp = tempfile::tempdir().unwrap();
    let roms = tmp.path().canonicalize().unwrap().join("roms");
    fs::create_dir(&roms).unwrap();
    let good = sevenz::RawArchive::stored(&[("a.md", &noise(3000, 1))]).build();
    let mut total = 0;
    for (i, (_, bytes)) in sevenz::corpus().iter().enumerate() {
        fs::write(roms.join(format!("{i:02}-0-good.7z")), &good).unwrap();
        fs::write(roms.join(format!("{i:02}-1.7z")), bytes).unwrap();
        for seed in 0..SEEDS {
            let name = format!("{i:02}-2-{seed:02}.7z");
            fs::write(roms.join(name), sevenz::mutated(bytes, seed)).unwrap();
        }
        total = i + 1;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        PANICS.fetch_add(1, Ordering::Relaxed);
        previous(info);
    }));
    let mut lib = Library::open_in_memory().unwrap();
    common::scan(&mut lib, &roms);
    assert_eq!(PANICS.load(Ordering::Relaxed), 0, "see the messages above");
    let games = lib.games().unwrap();
    let is_good = |g: &&emu_library::Game| g.path.to_str().unwrap().ends_with("-0-good.7z");
    assert_eq!(games.iter().filter(is_good).count(), total);
    println!(
        "{} of {} archives listed",
        games.len(),
        total as u64 * (SEEDS + 2)
    );
}
