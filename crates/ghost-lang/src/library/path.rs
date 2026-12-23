//! `path`: putting paths together and taking them apart. None of it looks at
//! what is on the disk.

use super::Args;
use crate::machine::Machine;
use crate::value::{Arity, Outcome, Value};
use std::path::{Component, MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path, is_separator};

pub(super) const METHODS: super::Functions = &[
    ("join", "path.join()", Arity(1, u8::MAX), join),
    ("basename", "path.basename()", Arity(1, 1), |machine, args| {
        let path = machine.string(args, 0)?;
        machine.text(basename(&path))
    }),
    ("dirname", "path.dirname()", Arity(1, 1), |machine, args| {
        let path = machine.string(args, 0)?;
        machine.text(dirname(&path))
    }),
    ("extname", "path.extname()", Arity(1, 1), |machine, args| {
        let path = machine.string(args, 0)?;
        machine.text(extname(&path).into())
    }),
    ("isAbsolute", "path.isAbsolute()", Arity(1, 1), |machine, args| {
        Ok(Value::Bool(Path::new(&**machine.string(args, 0)?).is_absolute()))
    }),
];

/// `path.join(...parts)`. Parts that are empty are left out.
fn join(machine: &mut Machine, args: Args) -> Outcome {
    let mut joined = String::new();
    for index in 0..args.count {
        let part = machine.string(args, index)?;
        if joined.ends_with(is_separator) {
            // Two separators at the start would name another computer on Windows.
            joined.push_str(part.trim_start_matches(is_separator));
            continue;
        }
        if !joined.is_empty() && !part.is_empty() {
            joined.push(MAIN_SEPARATOR);
        }
        joined.push_str(&part);
    }
    machine.text(if joined.is_empty() { joined } else { clean(&joined) })
}

/// The drive a path starts with on Windows, and the rest of it.
fn drive(path: &str) -> (&str, &str) {
    match Path::new(path).components().next() {
        Some(Component::Prefix(prefix)) => path.split_at(prefix.as_os_str().len()),
        _ => ("", path),
    }
}

/// The shortest way to write a path: without `.`, without doubled separators,
/// and with each `..` applied where it can be.
pub(super) fn clean(path: &str) -> String {
    let (drive, path) = drive(path);
    let drive = drive.replace('/', MAIN_SEPARATOR_STR);
    let rooted = path.starts_with(is_separator);
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split(is_separator) {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            // There is nothing above the root.
            ".." if rooted => {}
            _ => parts.push(part),
        }
    }
    let root = if rooted { MAIN_SEPARATOR_STR } else { "" };
    let rest = parts.join(MAIN_SEPARATOR_STR);
    match rest.as_str() {
        // A shared folder on another computer is a whole path by itself.
        "" if drive.starts_with(is_separator) => format!("{drive}{root}"),
        "" if !rooted => format!("{drive}."),
        _ => format!("{drive}{root}{rest}"),
    }
}

fn basename(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let path = drive(path).1.trim_end_matches(is_separator);
    match path.rsplit(is_separator).next() {
        None | Some("") => MAIN_SEPARATOR_STR.into(),
        Some(name) => name.into(),
    }
}

fn dirname(path: &str) -> String {
    let start = drive(path).0.len();
    let end = path[start..].rfind(is_separator).map_or(start, |at| start + at + 1);
    clean(&path[..end])
}

/// From the last dot of the last part, which it includes.
fn extname(path: &str) -> &str {
    let name = path.rfind(is_separator).map_or(0, |at| at + 1);
    path[name..].rfind('.').map_or("", |at| &path[name + at..])
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn paths_are_taken_apart() {
        for (path, cleaned, name, folder, extension) in [
            ("", ".", ".", ".", ""),
            ("/", "/", "/", "/", ""),
            ("//", "/", "/", "/", ""),
            ("a", "a", "a", ".", ""),
            ("a/b.txt", "a/b.txt", "b.txt", "a", ".txt"),
            ("a//b/../c/", "a/c", "c", "a/c", ""),
            ("../../a", "../../a", "a", "../..", ""),
            ("/../a", "/a", "a", "/", ""),
            ("a/..", ".", "..", "a", "."),
            (".hidden", ".hidden", ".hidden", ".", ".hidden"),
            ("a.b/c", "a.b/c", "c", "a.b", ""),
            ("a.tar.gz", "a.tar.gz", "a.tar.gz", ".", ".gz"),
        ] {
            assert_eq!(clean(path), cleaned, "clean {path}");
            assert_eq!(basename(path), name, "basename {path}");
            assert_eq!(dirname(path), folder, "dirname {path}");
            assert_eq!(extname(path), extension, "extname {path}");
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn either_separator_will_do() {
        assert_eq!(clean("C:/a\\b/../c"), "C:\\a\\c");
        assert_eq!(basename("C:\\a/b.txt"), "b.txt");
        assert_eq!(dirname("C:\\a/b.txt"), "C:\\a");
        assert_eq!(basename("C:\\"), "\\");
        assert_eq!(clean("//server/share/a/.."), "\\\\server\\share\\");
        assert_eq!(clean("//server/share"), "\\\\server\\share");
        assert_eq!(clean("C:"), "C:.");
    }
}
