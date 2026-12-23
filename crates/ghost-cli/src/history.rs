//! The lines that were typed before, in this session and earlier ones.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

/// How many are kept.
const MOST: usize = 1000;

#[derive(Default)]
pub struct History {
    entries: Vec<String>,
    /// Where they are kept, one to a line. Nobody is told when that fails: it is
    /// no reason to stop somebody from working.
    file: Option<PathBuf>,
}

impl History {
    /// The history of whoever is using the computer.
    pub fn load() -> History {
        let file = folder().map(|folder| folder.join("ghost").join("history"));
        History::from_file(file)
    }

    fn from_file(file: Option<PathBuf>) -> History {
        let text = file.as_ref().and_then(|file| fs::read(file).ok()).unwrap_or_default();
        let mut entries: Vec<_> = String::from_utf8_lossy(&text).lines().map(unescape).collect();
        let history = |entries| History { entries, file };
        if entries.len() <= MOST {
            return history(entries);
        }
        entries.drain(..entries.len() - MOST);
        let history = history(entries);
        let lines = history.entries.iter().map(|entry| escape(entry) + "\n");
        let _ = history.write(&lines.collect::<String>(), false);
        history
    }

    /// Adds a line, unless it is the same as the last. It is written down at once
    /// because a program can end the whole process.
    pub fn add(&mut self, entry: &str) {
        if self.entries.last().is_some_and(|last| last == entry) {
            return;
        }
        self.entries.push(entry.into());
        let _ = self.write(&(escape(entry) + "\n"), true);
    }

    fn write(&self, text: &str, at_the_end: bool) -> io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut options = OpenOptions::new();
        options.create(true).write(true).append(at_the_end).truncate(!at_the_end);
        // What somebody types is nobody else's business.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(file)?.write_all(text.as_bytes())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&self, place: usize) -> &str {
        &self.entries[place]
    }

    /// The nearest one before a place that is wanted.
    pub fn before(&self, place: usize, is_wanted: impl Fn(&str) -> bool) -> Option<usize> {
        (0..place.min(self.len())).rev().find(|place| is_wanted(self.get(*place)))
    }

    /// The nearest one after a place that is wanted.
    pub fn after(&self, place: usize, is_wanted: impl Fn(&str) -> bool) -> Option<usize> {
        (place + 1..self.len()).find(|place| is_wanted(self.get(*place)))
    }

    #[cfg(test)]
    pub fn of(entries: &[&str]) -> History {
        let entries = entries.iter().map(|entry| (*entry).to_owned()).collect();
        History { entries, file: None }
    }
}

/// Where programs keep what belongs to somebody but is not a document.
fn folder() -> Option<PathBuf> {
    let at = |name: &str| env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    if cfg!(windows) {
        return at("LOCALAPPDATA");
    }
    if cfg!(target_os = "macos") {
        return Some(at("HOME")?.join("Library/Application Support"));
    }
    at("XDG_DATA_HOME").or_else(|| Some(at("HOME")?.join(".local/share")))
}

/// Puts an entry on one line.
fn escape(entry: &str) -> String {
    entry.replace('\\', "\\\\").replace('\n', "\\n")
}

fn unescape(line: &str) -> String {
    let mut entry = String::with_capacity(line.len());
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        entry.push(match character {
            '\\' => match characters.next() {
                Some('n') => '\n',
                Some(other) => other,
                None => '\\',
            },
            _ => character,
        });
    }
    entry
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process;

    #[test]
    fn lines_outlast_a_session() {
        let folder = env::temp_dir().join(format!("ghost-history-{}", process::id()));
        let path = folder.join("ghost").join("history");
        let file = Some(path.clone());
        let mut history = History::from_file(file.clone());
        assert_eq!(history.len(), 0);
        for entry in ["x = \"a\\nb\"", "x", "x", "if (x) {\n\ty\n}"] {
            history.add(entry);
        }
        let again = History::from_file(file.clone());
        assert_eq!(again.entries, ["x = \"a\\nb\"", "x", "if (x) {\n\ty\n}"]);

        // Two sessions at once keep the lines of both.
        history.add("one");
        History::from_file(file.clone()).add("two");
        for number in 0..MOST {
            history.add(&number.to_string());
        }
        let last = History::from_file(file);
        assert_eq!((last.len(), last.get(0), last.get(MOST - 1)), (MOST, "0", "999"));
        assert_eq!(fs::read_to_string(path).unwrap().lines().count(), MOST);
        fs::remove_dir_all(&folder).unwrap();
    }
}
