//! What a scan writes to the log: the refused files are in `ScanReport::errors`, which the UI shows and logs without
//! their path; a second line here would count them twice, with the path. Alone in its binary (tracing is global).

mod common;

use std::sync::{Arc, Mutex};

use common::{Base, write};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Text of the events above `debug`.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<String>>>);

struct Text(String);

impl Visit for Text {
    fn record_debug(&mut self, _: &Field, value: &dyn std::fmt::Debug) {
        self.0 += &format!("{value:?} ");
    }
}

impl Subscriber for Lines {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= Level::INFO
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut text = Text(String::new());
        event.record(&mut text);
        self.0.lock().unwrap().push(text.0);
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

#[test]
fn refused_files_are_reported_not_logged() {
    let mut base = Base::in_memory();
    write(&base.roms.join("bad.7z"), b"7z not really");
    write(&base.roms.join("bad.zip"), b"not a zip");
    write(&base.roms.join("list.m3u"), b"absent.cue\n");
    write(&base.roms.join("huge.cue"), &[b' '; 65 * 1024]);
    #[allow(unused_mut)]
    let mut expected = 4;
    // Such names are refused by macOS, and need other calls on Windows.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let name = std::ffi::OsStr::from_bytes(b"bad\xFF.md");
        write(&base.roms.join(name), b"x");
        let game = base
            .roms
            .join("dos")
            .join(std::ffi::OsStr::from_bytes(b"game\xFF"));
        write(&game.join("RUN.EXE"), b"MZ");
        expected += 2;
    }
    let lines = Lines::default();
    let report = tracing::subscriber::with_default(lines.clone(), || base.scan());
    assert_eq!(report.errors.len(), expected, "{:#?}", report.errors);
    let lines = lines.0.lock().unwrap();
    assert!(lines.is_empty(), "{lines:#?}");
}
