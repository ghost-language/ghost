//! `ghost convert`, which rewrites programs from before 1.0.

use crate::files::{self, count};
use crate::{complain, look};
use ghost_lang::convert::{Converted, convert as rewrite};
use ghost_lang::render::Layout;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Rewrites files, and every program in folders. One that cannot be read as a
/// program is reported and left alone.
pub fn convert(paths: &[String]) -> ExitCode {
    let files = match files::programs(paths, "convert") {
        Ok(files) => files,
        Err(status) => return status,
    };

    let look = look(Layout::Drawn);
    let read = |path: &PathBuf, offers_everything| -> Result<(String, Converted), String> {
        let text = fs::read_to_string(path).map_err(|why| why.to_string())?;
        let name = path.to_string_lossy();
        Ok((text.clone(), rewrite(&name, &text, offers_everything, look)?))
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
    println!("{}", count(changed, "converted"));
    if failed > 0 {
        println!("{}", count(failed, "left as before"));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
