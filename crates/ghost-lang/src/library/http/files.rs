//! Files that are sent as they are (RFC 9110, §13 and §14).

use super::message::{Headers, values};
use super::server::written;
use crate::date::Date;
use crate::zone::Zone;
use std::fs::{self, File};
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// What is sent of a file.
pub(super) enum Found {
    Whole(File, u64),
    /// So many bytes from where it stands.
    Part(File, u64),
    /// The client has it already.
    Same,
    /// It ends before what was asked for.
    Beyond,
}

/// Whether a header of a request says anything about files.
pub(super) fn looks_at(name: &str) -> bool {
    matches!(name, "if-none-match" | "if-modified-since" | "if-range" | "range")
}

/// Opens a file for an answer and adds what its headers have to say.
pub(super) fn open(path: &Path, asked: &Headers, headers: &mut Headers) -> Option<Found> {
    let mut file = File::open(path).ok()?;
    let about = file.metadata().ok().filter(|about| about.is_file())?;
    let length = about.len();
    let changed = about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let changed = changed.unwrap_or_default();
    let mark = format!("\"{:x}-{:x}\"", length, changed.as_nanos());
    let time = Date::new(changed.as_secs() as i64, 0, Zone::Utc).map(|date| written(&date));

    let mut put = |name: &str, value: String| {
        if values(headers, name).next().is_none() {
            headers.push((name.into(), value));
        }
    };
    put("etag", mark.clone());
    if let Some(time) = &time {
        put("last-modified", time.clone());
    }
    // It may be kept, but only used after asking whether it is still the same.
    put("cache-control", "no-cache".into());
    put("accept-ranges", "bytes".into());

    let is_same = |value: &str| {
        let value = value.trim();
        value == "*" || value.strip_prefix("W/").unwrap_or(value) == mark
    };
    let mut marks = values(asked, "if-none-match").flat_map(|value| value.split(',')).peekable();
    let has_it = match marks.peek() {
        Some(_) => marks.any(is_same),
        // Whoever has it has got the time from here.
        None => time.is_some() && values(asked, "if-modified-since").next() == time.as_deref(),
    };
    if has_it {
        return Some(Found::Same);
    }
    let is_current = values(asked, "if-range")
        .next()
        .is_none_or(|value| value == mark || Some(value) == time.as_deref());
    let range = values(asked, "range").next().filter(|_| is_current);
    match range.and_then(|range| part(range, length)) {
        None => Some(Found::Whole(file, length)),
        Some(None) => {
            headers.push(("content-range".into(), format!("bytes */{length}")));
            Some(Found::Beyond)
        }
        Some(Some((first, last))) => {
            file.seek(SeekFrom::Start(first)).ok()?;
            headers.push(("content-range".into(), format!("bytes {first}-{last}/{length}")));
            Some(Found::Part(file, last - first + 1))
        }
    }
}

/// The first and the last byte that a range stands for, or nothing if there are none. One
/// that can't be read, or asks for several parts, is as if it were not there.
fn part(range: &str, length: u64) -> Option<Option<(u64, u64)>> {
    let (first, last) = range.strip_prefix("bytes=")?.split_once('-')?;
    let number = |text: &str| text.trim().parse::<u64>().ok();
    let (first, last) = match (first.trim(), last.trim()) {
        ("", last) => (length.saturating_sub(number(last)?), length.checked_sub(1)),
        (first, "") => (number(first)?, length.checked_sub(1)),
        (first, last) => {
            let (first, last) = (number(first)?, number(last)?);
            if last < first {
                return None;
            }
            (first, length.checked_sub(1).map(|end| end.min(last)))
        }
    };
    Some(last.filter(|last| first <= *last).map(|last| (first, last)))
}

/// The file in a folder that an address leads to. One whose name begins with a dot is
/// nobody's business, and a folder stands for its `index.html`.
pub(super) fn inside(folder: &Path, path: &str) -> Option<PathBuf> {
    let mut found = folder.to_path_buf();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        // On Windows `a:b` and names with a `\` lead elsewhere.
        if part.starts_with('.') || part.contains(['\\', ':', '\0']) {
            return None;
        }
        found.push(part);
    }
    if found.is_dir() {
        found.push("index.html");
    }
    fs::metadata(&found).ok().filter(|about| about.is_file()).map(|_| found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_a_part_of_a_file() {
        for (range, want) in [
            ("bytes=0-4", Some(Some((0, 4)))),
            ("bytes=5-", Some(Some((5, 9)))),
            ("bytes=5-50", Some(Some((5, 9)))),
            ("bytes=-3", Some(Some((7, 9)))),
            ("bytes=-30", Some(Some((0, 9)))),
            ("bytes=10-", Some(None)),
            ("bytes=-0", Some(None)),
            ("bytes=4-2", None),
            ("bytes=0-1,3-4", None),
            ("lines=0-1", None),
        ] {
            assert_eq!(part(range, 10), want, "{range}");
        }
        assert_eq!(part("bytes=0-", 0), Some(None));
    }

    #[test]
    fn no_address_leads_out_of_a_folder() {
        for path in ["..", "a/../..", ".git/config", "a\\..\\b", "c:", "/etc/../.."] {
            assert_eq!(inside(Path::new("."), path), None, "{path}");
        }
        assert!(inside(Path::new("."), "/Cargo.toml").is_some());
    }
}
