//! The programs that a command is given to rewrite.

use crate::complain;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

/// The files among some paths, and every program in the folders. Says what is wrong if
/// there are none, or one can't be read. The error is how the process has to end.
pub fn programs(paths: &[String], what_for: &str) -> Result<Vec<PathBuf>, ExitCode> {
    let files = gathered(paths, ".gs")?;
    if files.is_empty() {
        complain(&format!("there is nothing to {what_for}: name a file or a folder"));
        return Err(ExitCode::from(2));
    }
    Ok(files)
}

/// The files among some paths, and those in the folders whose names have an ending. Says
/// what is wrong if one can't be read.
pub fn gathered(paths: &[String], ending: &str) -> Result<Vec<PathBuf>, ExitCode> {
    let mut files = Vec::new();
    for path in paths {
        if let Err(why) = gather(Path::new(path), ending, &mut files) {
            complain(&format!("could not read {path}: {why}"));
            return Err(ExitCode::FAILURE);
        }
    }
    Ok(files)
}

/// `1 test`, or how ever many there are.
pub fn counted(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

/// `1 file converted`, or how ever many there are.
pub fn count(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 file {what}"),
        _ => format!("{count} files {what}"),
    }
}

fn gather(path: &Path, ending: &str, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if !path.is_dir() {
        fs::metadata(path)?;
        files.push(path.to_owned());
        return Ok(());
    }
    let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let (path, kind) = (entry.path(), entry.file_type()?);
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir() && !name.starts_with('.') {
            gather(&path, ending, files)?;
        } else if kind.is_file() && name.len() > ending.len() && name.ends_with(ending) {
            files.push(path);
        }
    }
    Ok(())
}
