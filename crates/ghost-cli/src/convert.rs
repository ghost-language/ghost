//! `ghost convert`, which rewrites programs from before 1.0.

use crate::complain;
use ghost_lang::color::Profile;
use ghost_lang::convert::{Converted, convert as rewrite};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

/// Rewrites files, and every program in folders. One that cannot be read as a
/// program is reported and left alone.
pub fn convert(paths: &[String]) -> ExitCode {
    let mut files = Vec::new();
    for path in paths {
        if let Err(why) = gather(Path::new(path), &mut files) {
            complain(&format!("could not read {path}: {why}"));
            return ExitCode::FAILURE;
        }
    }
    if files.is_empty() {
        complain("there is nothing to convert: name a file or a folder");
        return ExitCode::from(2);
    }

    let profile = Profile::detect(&io::stderr());
    let read = |path: &PathBuf, offers_everything| -> Result<(String, Converted), String> {
        let text = fs::read_to_string(path).map_err(|why| why.to_string())?;
        let name = path.to_string_lossy();
        Ok((text.clone(), rewrite(&name, &text, offers_everything, profile)?))
    };
    // A file used to offer everything it declares, so what is imported has to be
    // known before any of them is written.
    let mut imported = HashSet::new();
    for path in &files {
        if let Ok((_, converted)) = read(path, false) {
            let folder = path.parent().unwrap_or(Path::new(""));
            for import in converted.imports {
                // An import counts from its own file, or from the program's folder.
                let mut folders = [folder].into_iter().chain(paths.iter().map(Path::new));
                let file = format!("{import}.gs");
                imported.extend(folders.find_map(|near| near.join(&file).canonicalize().ok()));
            }
        }
    }

    let (mut changed, mut failed) = (0, 0);
    for path in &files {
        let is_imported = path.canonicalize().is_ok_and(|path| imported.contains(&path));
        match read(path, is_imported) {
            Ok((text, converted)) if text == converted.text => {}
            Ok((_, converted)) => match fs::write(path, converted.text) {
                Ok(()) => changed += 1,
                Err(why) => {
                    complain(&format!("could not write {}: {why}", path.display()));
                    failed += 1;
                }
            },
            Err(why) => {
                eprintln!("{why}");
                failed += 1;
            }
        }
    }
    let count = |count, what: &str| match count {
        1 => format!("1 file {what}"),
        _ => format!("{count} files {what}"),
    };
    println!("{}", count(changed, "converted"));
    if failed > 0 {
        println!("{}", count(failed, "left as before"));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn gather(path: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if !path.is_dir() {
        fs::metadata(path)?;
        files.push(path.to_owned());
        return Ok(());
    }
    let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let (path, kind) = (entry.path(), entry.file_type()?);
        if kind.is_dir() && !entry.file_name().to_string_lossy().starts_with('.') {
            gather(&path, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "gs") {
            files.push(path);
        }
    }
    Ok(())
}
