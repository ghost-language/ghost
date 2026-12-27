//! Times the programs in `benchmarks/` under each interpreter it is given.
//!
//! Usage: `ghost-bench <ghost> [<ghost>...] [--long] [--runs N]`. Lua 5.4 joins in when it
//! is installed, because twice its time is the target in `RUST.md`, and so do PHP and Node.
//! `--long` takes the programs in `benchmarks/long/`, which run long enough that how
//! fast an interpreter starts hardly matters.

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
    let mut is_long = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--runs" {
            runs = args
                .next()
                .and_then(|n| n.parse().ok())
                .filter(|n| *n > 0)
                .ok_or("expected a number after --runs")?;
        } else if arg == "--long" {
            is_long = true;
        } else {
            binaries.push(fs::canonicalize(&arg).map_err(|why| format!("{arg}: {why}"))?);
        }
    }
    if binaries.is_empty() {
        return Err("usage: ghost-bench <ghost> [<ghost>...] [--long] [--runs N]".into());
    }

    let others: Vec<Other> = OTHERS.into_iter().filter(Other::is_there).collect();
    let mut directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../benchmarks");
    if is_long {
        directory.push("long");
    }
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
    others.iter().for_each(|other| print!("{:>12}", other.name));
    println!();

    let mut agreed = true;
    for program in programs {
        let name = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        print!("{name:<12}");
        // Not everything is written in every language.
        let measured = |other: &Other| {
            let program = program.with_extension(other.extension);
            let is_written = program.exists();
            is_written
                .then(|| best(Path::new(other.binary), other.options, &program, runs))
                .transpose()
        };
        let known: Vec<_> = others.iter().map(measured).collect::<Result<_, _>>()?;
        let lua = others.iter().zip(&known).find(|(other, _)| other.name == "lua");
        let lua = lua.and_then(|(_, known)| Some(known.as_ref()?.0));
        let mut answers = Vec::new();
        for binary in &binaries {
            let (time, answer) = best(binary, &[], &program, runs)?;
            let ratio = lua.map_or(String::new(), |lua| {
                format!(" ({:.1}x)", time.as_secs_f64() / lua.as_secs_f64())
            });
            print!("{:>22}", format!("{:.1} ms{ratio}", time.as_secs_f64() * 1e3));
            answers.push(answer);
        }
        for known in known {
            let Some((time, answer)) = known else {
                print!("{:>12}", "-");
                continue;
            };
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

/// An interpreter of another language.
struct Other {
    name: &'static str,
    binary: &'static str,
    options: &'static [&'static str],
    extension: &'static str,
    /// What its version begins with.
    version: &'static str,
}

const OTHERS: [Other; 5] = [
    Other { name: "lua", binary: "lua5.4", options: &[], extension: "lua", version: "Lua 5.4" },
    Other { name: "luajit", binary: "luajit", options: &[], extension: "lua", version: "LuaJIT" },
    Other { name: "php", binary: "php", options: &["-n"], extension: "php", version: "PHP" },
    // What it has against slow programs has to be asked for.
    Other {
        name: "php + jit",
        binary: "php",
        options: &[
            "-dopcache.enable_cli=1",
            "-dopcache.jit_buffer_size=64M",
            "-dopcache.jit=tracing",
        ],
        extension: "php",
        version: "PHP",
    },
    Other { name: "node", binary: "node", options: &[], extension: "js", version: "v" },
];

impl Other {
    fn is_there(&self) -> bool {
        let version = Command::new(self.binary).arg("-v").output();
        version.is_ok_and(|output| output.stdout.starts_with(self.version.as_bytes()))
    }
}

/// The fastest of several whole-process runs: anything slower is the machine
/// doing something else.
fn best(
    binary: &Path,
    options: &[&str],
    program: &Path,
    runs: u32,
) -> Result<(Duration, String), String> {
    let mut fastest = Duration::MAX;
    let mut answer = String::new();
    for _ in 0..runs {
        let started = Instant::now();
        let output = Command::new(binary)
            .args(options)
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
