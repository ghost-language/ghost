//! Runs every case against one implementation of Ghost. See `README.md`.

mod case;
mod run;

use case::{CaseFile, Expectation, GoBehaviour, Report};
use run::{Implementation, Outcome};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::{env, fs, thread};

const USAGE: &str = "\
Usage: ghost-conformance (--go | --rust) <binary> [options] [filter]

Runs the cases whose `file/name` contains the filter, or all of them.

Options:
  --bless    record what Go does as the expected result (needs --go)
  --light    skip the cases that exhaust memory or time on purpose
  --waiting N  how many cases may stop at something not in Rust yet. Any other
             number fails, so that it can only be changed on purpose
  --list     name each case that is waiting, and what it stopped at
  --jobs N   how many to run at once";

struct Options {
    implementation: Implementation,
    binary: PathBuf,
    bless: bool,
    light: bool,
    list: bool,
    jobs: usize,
    waiting: Option<usize>,
    filter: String,
}

fn options() -> Result<Options, String> {
    let mut chosen = None;
    let (mut bless, mut light, mut list) = (false, false, false);
    let mut filter = String::new();
    let mut waiting = None;
    let mut jobs = thread::available_parallelism().map_or(1, usize::from);
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--go" | "--rust" => {
                let which = if arg == "--go" { Implementation::Go } else { Implementation::Rust };
                let binary = args.next().ok_or("expected a path to the binary")?;
                let binary = fs::canonicalize(&binary).map_err(|why| format!("{binary}: {why}"))?;
                chosen = Some((which, binary));
            }
            "--bless" => bless = true,
            "--light" => light = true,
            "--list" => list = true,
            "--jobs" => {
                jobs = args
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|n| *n > 0)
                    .ok_or("expected a number after --jobs")?;
            }
            "--waiting" => {
                let count = args.next().and_then(|n| n.parse().ok());
                waiting = Some(count.ok_or("expected a number after --waiting")?);
            }
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ => filter = arg,
        }
    }

    let (implementation, binary) = chosen.ok_or("expected --go or --rust")?;
    if bless && implementation == Implementation::Rust {
        return Err("--bless records Go: a Rust difference is a bug or a ledger entry".into());
    }
    Ok(Options { implementation, binary, bless, light, list, jobs, waiting, filter })
}

fn main() -> ExitCode {
    let options = match options() {
        Ok(options) => options,
        Err(why) => {
            eprintln!("{why}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match check(&options) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}

fn check(options: &Options) -> Result<bool, String> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.parent().ok_or("the crate has no parent directory")?;
    let mut files = load(&here.join("cases"))?;

    let mut light = Vec::new();
    let mut heavy = Vec::new();
    for (path, file) in &files {
        for (index, case) in file.cases.iter().enumerate() {
            let title = format!("{}/{}", stem(path), case.name);
            if !title.contains(&options.filter) || (case.heavy && options.light) {
                continue;
            }
            if case.heavy { &mut heavy } else { &mut light }.push((path.clone(), index, title));
        }
    }

    let results = Mutex::new(Vec::new());
    let work = |queue: &[(PathBuf, usize, String)], jobs: usize| {
        let next = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..jobs {
                scope.spawn(|| {
                    while let Some((path, index, title)) =
                        queue.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let case = &files[path].cases[*index];
                        let outcome = run::run(&options.binary, root, case);
                        results.lock().unwrap_or_else(PoisonError::into_inner).push((
                            path.clone(),
                            *index,
                            title.clone(),
                            outcome,
                        ));
                    }
                });
            }
        });
    };
    work(&light, options.jobs);
    // Each of these can take gigabytes, so only two run together.
    work(&heavy, options.jobs.min(2));

    let mut results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    results.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));

    let total = results.len();
    let (mut failed, mut waiting) = (0, 0);
    for (path, index, title, outcome) in results {
        let outcome = outcome.map_err(|why| format!("{title}: {why}"))?;
        let file = files.get_mut(&path).expect("every result came from a file");
        if options.bless {
            bless(&mut file.cases[index], &outcome)?;
        }
        if let Some(why) = run::judge(&file.cases[index], &outcome, options.implementation) {
            if options.implementation == Implementation::Rust && run::is_unfinished(&outcome) {
                waiting += 1;
                if options.list {
                    println!("waiting {title}: {}", outcome.err.lines().next().unwrap_or_default());
                }
                continue;
            }
            failed += 1;
            println!("FAILED {title}\n  {}\n", why.replace('\n', "\n  "));
        }
    }

    if options.bless {
        for (path, file) in &files {
            let text = case::write(file).map_err(|why| format!("{}: {why}", path.display()))?;
            fs::write(path, text).map_err(|why| format!("{}: {why}", path.display()))?;
        }
    }

    println!("{} of {total} cases passed", total - failed - waiting);
    if waiting > 0 {
        println!("{waiting} are waiting for something that is not in Rust yet");
    }
    if total == 0 {
        return Err("nothing matched, so nothing was checked".into());
    }
    if let Some(expected) = options.waiting
        && expected != waiting
    {
        println!("expected {expected} to be waiting: if this is progress, change the number");
        return Ok(false);
    }
    Ok(failed == 0)
}

fn bless(case: &mut case::Case, outcome: &Outcome) -> Result<(), String> {
    let exact = || {
        let exit = outcome.exit.ok_or_else(|| format!("`{}` did not finish", case.name))?;
        Ok::<_, String>(Expectation::exact(outcome.out.clone(), outcome.err.clone(), exit))
    };
    match &case.go {
        // Wording that belongs to a library stays unrecorded.
        None if matches!(case.expected.report, Some(Report::Fault(_))) => {}
        None => case.expected = exact()?,
        Some(GoBehaviour::Prints(_)) => case.go = Some(GoBehaviour::Prints(exact()?)),
        Some(_) => {}
    }
    Ok(())
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn load(directory: &Path) -> Result<BTreeMap<PathBuf, CaseFile>, String> {
    let entries =
        fs::read_dir(directory).map_err(|why| format!("{}: {why}", directory.display()))?;
    let mut files = BTreeMap::new();
    for entry in entries {
        let path = entry.map_err(|why| why.to_string())?.path();
        if path.extension().is_some_and(|extension| extension == "cases") {
            let text =
                fs::read_to_string(&path).map_err(|why| format!("{}: {why}", path.display()))?;
            let file = case::parse(&text).map_err(|why| format!("{}: {why}", path.display()))?;
            files.insert(path, file);
        }
    }
    Ok(files)
}

#[cfg(test)]
mod front_end;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_ledger_entry_has_a_case() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let plan = fs::read_to_string(here.join("../RUST.md")).unwrap();
        let ledger = plan.split("## 4. ").nth(1).unwrap().split("## 5. ").next().unwrap();
        let recorded: BTreeSet<String> = ledger
            .lines()
            .filter_map(|line| line.strip_prefix("| ")?.split_once(" |"))
            .map(|(id, _)| id.to_string())
            .filter(|id| id != "ID")
            .collect();
        let files = load(&here.join("cases")).unwrap();
        let covered = files.values().flat_map(|file| &file.cases).flat_map(|case| &case.ledger);
        assert_eq!(recorded.len(), 102);
        assert_eq!(recorded, covered.cloned().collect());
    }
}
