//! Writer of the `.zip` handed to a DOS core, from a game folder (`snapshot.rs`) or from a `.7z` (`zip_copy.rs`):
//! nothing compressed, Zip64 where needed, same bytes for the same content.

use std::fs::File;
use std::io::{self, BufWriter, Write};

use zip::result::ZipResult;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

const BUFFER: usize = 64 * 1024;

pub(crate) struct StoredZip<'f>(ZipWriter<BufWriter<&'f mut File>>);

impl<'f> StoredZip<'f> {
    pub fn new(file: &'f mut File) -> Self {
        Self(ZipWriter::new(BufWriter::with_capacity(BUFFER, file)))
    }

    /// `name` ends with `/`.
    pub fn folder(&mut self, name: &str) -> ZipResult<()> {
        self.0.add_directory(name, options(None))
    }

    /// What is written next is the content of this file, `size` bytes. `mtime`: nanoseconds since the Unix epoch.
    pub fn file(&mut self, name: &str, size: u64, mtime: Option<u128>) -> ZipResult<()> {
        let large = size >= u64::from(u32::MAX);
        self.0.start_file(name, options(mtime).large_file(large))
    }

    pub fn finish(self) -> ZipResult<()> {
        self.0.finish()?.flush()?;
        Ok(())
    }
}

impl Write for StoredZip<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

fn options(mtime: Option<u128>) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(dos_time(mtime))
}

/// MS-DOS date of a modification time (UTC; DOS has no time zone). Clamped to the zip range 1980-2107; unknown
/// or folder ⇒ 1980-01-01 00:00.
pub(crate) fn dos_time(mtime_ns: Option<u128>) -> DateTime {
    let Some(ns) = mtime_ns else {
        return DateTime::default();
    };
    let secs = i64::try_from(ns / 1_000_000_000).unwrap_or(i64::MAX);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    if year > 2107 {
        return DateTime::from_date_and_time(2107, 12, 31, 23, 59, 58).unwrap_or_default();
    }
    let Some(year) = u16::try_from(year).ok().filter(|&y| y >= 1980) else {
        return DateTime::default();
    };
    // Bounded by construction: hour < 24, minute < 60, second < 60.
    DateTime::from_date_and_time(
        year,
        month,
        day,
        (rem / 3600) as u8,
        (rem % 3600 / 60) as u8,
        (rem % 60) as u8,
    )
    .unwrap_or_default()
}

/// Proleptic Gregorian (year, month, day) of a day count since 1970-01-01 (H. Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_dates() {
        let ns = |secs: u64| Some(u128::from(secs) * 1_000_000_000);
        let parts = |d: DateTime| {
            (
                d.year(),
                d.month(),
                d.day(),
                d.hour(),
                d.minute(),
                d.second(),
            )
        };
        assert_eq!(parts(dos_time(None)), (1980, 1, 1, 0, 0, 0));
        assert_eq!(parts(dos_time(ns(0))), (1980, 1, 1, 0, 0, 0), "before 1980");
        // 2000-02-29 12:34:56 UTC.
        assert_eq!(parts(dos_time(ns(951_827_696))), (2000, 2, 29, 12, 34, 56));
        // 1980-01-01 00:00:01 UTC: seconds rounded down to even by the zip format.
        assert_eq!(parts(dos_time(ns(315_532_801))), (1980, 1, 1, 0, 0, 0));
        assert_eq!(parts(dos_time(Some(u128::MAX))).0, 2107);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(20_819), (2027, 1, 1));
    }
}
