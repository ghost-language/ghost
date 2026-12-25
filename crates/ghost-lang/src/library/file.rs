//! `file`: reading and changing files. A path is counted from the program's own
//! folder, wherever Ghost was started.

use super::Args;
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::machine::import::reason;
use crate::ops::{MAX_TEXT, fault};
use crate::value::{Arity, Outcome, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub(super) const METHODS: super::Functions = &[
    ("read", "file.read()", Arity(1, 1), read),
    ("readBytes", "file.readBytes()", Arity(1, 1), |machine, args| {
        let (_, bytes) = read_all(machine, args)?;
        if bytes.len() > MAX_TEXT {
            return Err(super::bytes::too_long());
        }
        Ok(machine.heap.bytes(bytes))
    }),
    ("write", "file.write()", Arity(2, 2), write),
    ("append", "file.append()", Arity(2, 2), append),
    ("exists", "file.exists()", Arity(1, 1), |machine, args| {
        Ok(Value::Bool(machine.path(args, 0)?.exists()))
    }),
    ("isDirectory", "file.isDirectory()", Arity(1, 1), |machine, args| {
        let path = machine.path(args, 0)?;
        let about = fs::metadata(&path).map_err(|why| failed(args, "stat", &path, &why))?;
        Ok(Value::Bool(about.is_dir()))
    }),
    ("size", "file.size()", Arity(1, 1), |machine, args| {
        let path = machine.path(args, 0)?;
        let about = fs::metadata(&path).map_err(|why| failed(args, "stat", &path, &why))?;
        Ok(Value::Integer(about.len() as i64))
    }),
    ("delete", "file.delete()", Arity(1, 1), delete),
    ("mkdir", "file.mkdir()", Arity(1, 1), |machine, args| {
        let path = machine.path(args, 0)?;
        let made = fs::create_dir_all(&path);
        made.map_err(|why| failed(args, "mkdir", &path, &why)).map(|()| Value::Null)
    }),
    ("list", "file.list()", Arity(1, 1), list),
    ("copy", "file.copy()", Arity(2, 2), copy),
    ("move", "file.move()", Arity(2, 2), |machine, args| {
        let (from, to) = (machine.path(args, 0)?, machine.path(args, 1)?);
        match fs::rename(&from, &to) {
            Ok(()) => Ok(Value::Null),
            Err(why) => {
                let what = format!("rename {}", from.display());
                Err(failed(args, &what, &to, &why))
            }
        }
    }),
];

impl Machine {
    /// An argument that is a path, as the system needs it.
    pub(super) fn path(&mut self, args: Args, index: usize) -> Outcome<PathBuf> {
        let path = self.string(args, index)?;
        // Taking `.` and `..` out first is what makes `a/../b` work without `a`.
        Ok(super::path::clean(&self.files.root().join(&**path).to_string_lossy()).into())
    }
}

/// What the system would not do, and why.
#[cold]
fn failed(args: Args, what: &str, path: &Path, why: &io::Error) -> Box<Fault> {
    let (name, path, why) = (args.name, path.display(), reason(why));
    fault(Kind::System, format!("`{name}` failed: {what} {path}: {why}"))
}

/// Why a file did not open. Windows says of a folder that access is denied.
#[cold]
fn unopened(args: Args, what: &str, path: &Path, why: io::Error) -> Box<Fault> {
    if cfg!(windows) && why.kind() == io::ErrorKind::PermissionDenied && path.is_dir() {
        return failed(args, what, path, &io::ErrorKind::IsADirectory.into());
    }
    failed(args, "open", path, &why)
}

/// What is in a file, or a little more than there may be.
fn read_all(machine: &mut Machine, args: Args) -> Outcome<(PathBuf, Vec<u8>)> {
    let path = machine.path(args, 0)?;
    let file = File::open(&path).map_err(|why| unopened(args, "read", &path, why))?;
    let mut bytes = Vec::new();
    // One byte too many is enough to know that it is too long.
    let length = file.metadata().map_or(0, |about| about.len().min(MAX_TEXT as u64));
    bytes.reserve(length as usize + 1);
    let mut start = file.take(MAX_TEXT as u64 + 1);
    start.read_to_end(&mut bytes).map_err(|why| failed(args, "read", &path, &why))?;
    Ok((path, bytes))
}

fn read(machine: &mut Machine, args: Args) -> Outcome {
    let (path, bytes) = read_all(machine, args)?;
    let text = String::from_utf8(bytes).map_err(|why| {
        let (name, path) = (args.name, path.display());
        let at = why.utf8_error().valid_up_to();
        let message = format!("`{name}` failed: read {path}: it is not text from byte {at} on");
        let help = "`file.readBytes()` reads a file that is not text in UTF-8";
        Box::new(Fault::new(Kind::System, message).with_help(help))
    })?;
    machine.text(text)
}

/// Text or bytes, to write to a file.
fn content(machine: &Machine, args: Args, end: &[u8]) -> Outcome<Vec<u8>> {
    match machine.argument(args, 1) {
        Value::String(text) => Ok([text.as_bytes(), end].concat()),
        Value::Bytes(bytes) => Ok(bytes.read().clone()),
        other => Err(args.refuse(1, "a string or bytes", other)),
    }
}

/// `file.write(path, content)`: replaces what is in a file, making it if need be.
fn write(machine: &mut Machine, args: Args) -> Outcome {
    let (path, content) = (machine.path(args, 0)?, content(machine, args, b"")?);
    let file = OpenOptions::new().write(true).truncate(true).create(true).open(&path);
    let mut file = file.map_err(|why| unopened(args, "open", &path, why))?;
    let written = file.write_all(&content);
    written.map_err(|why| failed(args, "write", &path, &why)).map(|()| Value::Null)
}

/// `file.append(path, content)`: adds a line or some bytes to a file, making it if need be.
fn append(machine: &mut Machine, args: Args) -> Outcome {
    // In one go, so that lines from two programs do not mix.
    let (path, content) = (machine.path(args, 0)?, content(machine, args, b"\n")?);
    let file = OpenOptions::new().append(true).create(true).open(&path);
    let mut file = file.map_err(|why| unopened(args, "open", &path, why))?;
    let written = file.write_all(&content);
    written.map_err(|why| failed(args, "write", &path, &why)).map(|()| Value::Null)
}

/// `file.delete(path)`: removes a file, or a folder with nothing in it.
fn delete(machine: &mut Machine, args: Args) -> Outcome {
    let path = machine.path(args, 0)?;
    // A link to a folder is not one.
    let folder = fs::symlink_metadata(&path).is_ok_and(|about| about.is_dir());
    let gone = if folder { fs::remove_dir(&path) } else { fs::remove_file(&path) };
    gone.map_err(|why| failed(args, "remove", &path, &why)).map(|()| Value::Null)
}

/// `file.list(path)`: the names in a folder, in order.
fn list(machine: &mut Machine, args: Args) -> Outcome {
    let path = machine.path(args, 0)?;
    let names = fs::read_dir(&path).and_then(|entries| {
        let names = entries.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()));
        names.collect::<io::Result<Vec<_>>>()
    });
    let mut names = names.map_err(|why| failed(args, "open", &path, &why))?;
    names.sort_unstable();
    let names = names.into_iter().map(|name| machine.heap.string(name)).collect();
    Ok(machine.heap.list(names))
}

/// `file.copy(from, to)`.
fn copy(machine: &mut Machine, args: Args) -> Outcome {
    let (from, to) = (machine.path(args, 0)?, machine.path(args, 1)?);
    let wrong = |what: &str, path: &Path, why: io::Error| failed(args, what, path, &why);
    let about = fs::metadata(&from).map_err(|why| wrong("stat", &from, why))?;
    if about.is_dir() {
        return Err(wrong("read", &from, io::ErrorKind::IsADirectory.into()));
    }
    let mut source = File::open(&from).map_err(|why| wrong("open", &from, why))?;
    // Opening the copy empties it, which would leave nothing to copy.
    if same_file(&from, &to) {
        return Ok(Value::Null);
    }
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        options.mode(about.mode());
    }
    let mut target = options.open(&to).map_err(|why| wrong("open", &to, why))?;
    io::copy(&mut source, &mut target).map_err(|why| wrong("write", &to, why))?;
    Ok(Value::Null)
}

/// Whether two paths lead to one file, by whatever names.
fn same_file(one: &Path, other: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let place = |path| fs::metadata(path).ok().map(|about| (about.dev(), about.ino()));
        place(one).is_some_and(|one| Some(one) == place(other))
    }
    #[cfg(not(unix))]
    {
        let place = |path| fs::canonicalize(path).ok();
        place(one).is_some_and(|one| Some(one) == place(other))
    }
}
