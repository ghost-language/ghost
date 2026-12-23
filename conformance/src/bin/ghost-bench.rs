//! Times the programs in `benchmarks/` under each interpreter it is given.
//!
//! Usage: `ghost-bench <ghost> [<ghost>...] [--runs N]`. Lua 5.4 joins in when it
//! is installed, because twice its time is the target in `RUST.md`.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};
use std::{env, fs};

fn main() -> ExitCode {
    match measure() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}

fn measure() -> Result<bool, String> {
    let mut binaries = Vec::new();
    let mut runs = 5;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--runs" {
            runs = args
                .next()
                .and_then(|n| n.parse().ok())
                .filter(|n| *n > 0)
                .ok_or("expected a number after --runs")?;
        } else {
            binaries.push(fs::canonicalize(&arg).map_err(|why| format!("{arg}: {why}"))?);
        }
    }
    if binaries.is_empty() {
        return Err("usage: ghost-bench <ghost> [<ghost>...] [--runs N]".into());
    }

    let lua = ["lua5.4", "lua"].into_iter().find(|name| {
        let version = Command::new(name).arg("-v").output();
        version.is_ok_and(|output| output.stdout.starts_with(b"Lua 5.4"))
    });
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../benchmarks");
    let mut programs: Vec<PathBuf> = fs::read_dir(&directory)
        .map_err(|why| format!("{}: {why}", directory.display()))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "gs"))
        .collect();
    programs.sort();

    print!("{:<12}", "");
    for binary in &binaries {
        print!("{:>22}", binary.file_name().unwrap_or_default().to_string_lossy());
    }
    println!("{}", if lua.is_some() { format!("{:>12}", "lua") } else { String::new() });

    let mut agreed = true;
    for program in programs {
        let name = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let reference = lua
            .map(|lua| best(Path::new(lua), &program.with_extension("lua"), runs))
            .transpose()?;
        print!("{name:<12}");
        let mut answers = Vec::new();
        for binary in &binaries {
            let (time, answer) = best(binary, &program, runs)?;
            let ratio = reference.as_ref().map_or(String::new(), |(lua, _)| {
                format!(" ({:.1}x)", time.as_secs_f64() / lua.as_secs_f64())
            });
            print!("{:>22}", format!("{:.1} ms{ratio}", time.as_secs_f64() * 1e3));
            answers.push(answer);
        }
        if let Some((time, answer)) = reference {
            print!("{:>12}", format!("{:.1} ms", time.as_secs_f64() * 1e3));
            answers.push(answer);
        }
        println!();
        // Times are only comparable when everyone did the same work.
        if answers.iter().any(|answer| *answer != answers[0]) {
            println!("  the answers differ: {answers:?}");
            agreed = false;
        }
    }
    Ok(agreed)
}

/// The fastest of several whole-process runs: anything slower is the machine
/// doing something else.
fn best(binary: &Path, program: &Path, runs: u32) -> Result<(Duration, String), String> {
    let mut fastest = Duration::MAX;
    let mut answer = String::new();
    for _ in 0..runs {
        let started = Instant::now();
        let output = Command::new(binary)
            .arg(program)
            .output()
            .map_err(|why| format!("{}: {why}", binary.display()))?;
        fastest = fastest.min(started.elapsed());
        if !output.status.success() {
            let why = String::from_utf8_lossy(&output.stderr).into_owned();
            return Err(format!("{} failed: {why}", program.display()));
        }
        answer = String::from_utf8_lossy(&output.stdout).trim().to_string();
    }
    Ok((fastest, answer))
}
