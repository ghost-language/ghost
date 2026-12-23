//! Running one program and comparing what it did.

use crate::case::{Case, Expectation, GoBehaviour, Report};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

#[derive(Clone, Copy, PartialEq)]
pub enum Implementation {
    Go,
    Rust,
}

pub struct Outcome {
    pub out: String,
    pub err: String,
    /// `None` when the program had to be stopped.
    pub exit: Option<i32>,
}

/// A directory that goes away with the case that used it.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "ghost-conformance-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        // Resolved, because Ghost prints resolved paths and macOS links /tmp.
        let path = std::env::temp_dir().canonicalize()?.join(name);
        fs::create_dir(&path)?;
        Ok(Scratch(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(binary: &Path, root: &Path, case: &Case) -> io::Result<Outcome> {
    let scratch = Scratch::new()?;
    // Listening on a port and letting go of it is how to find a free one. The
    // busy one stays held until the program has finished with it.
    let port = listen()?.local_addr()?.port().to_string();
    let busy = listen()?;
    let busy_port = busy.local_addr()?.port().to_string();
    let directory = &scratch.0;

    if let Some(source) = &case.copy {
        copy(&root.join(source), directory)?;
    }
    if !case.program.is_empty() {
        fs::write(
            directory.join("main.gs"),
            expand(&case.program).replace("{{port}}", &port).replace("{{busy-port}}", &busy_port),
        )?;
    }
    for (path, content) in &case.files {
        let path = directory.join(path);
        fs::create_dir_all(path.parent().unwrap_or(directory))?;
        fs::write(path, content)?;
    }

    let mut command = limited(binary, case.heavy);
    match &case.args {
        Some(args) => command.args(args),
        None => command.arg("main.gs"),
    };
    command
        .current_dir(directory)
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| {
            // What a process needs to start, and nothing a program could notice.
            ["PATH", "HOME", "SystemRoot", "TEMP", "TMP"].iter().any(|kept| name == *kept)
        }))
        .env("TZ", "UTC")
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command.spawn()?;
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let out = collect(child.stdout.take().expect("stdout is piped"));
    let err = collect(child.stderr.take().expect("stderr is piped"));

    // A program that exits without reading closes the pipe, which is fine.
    let _ = stdin.write_all(case.stdin.as_deref().unwrap_or("").as_bytes());
    drop(stdin);

    let patience = match (&case.go, case.heavy) {
        (Some(GoBehaviour::Hangs), _) => Duration::from_secs(5),
        (_, true) => Duration::from_secs(60),
        _ => Duration::from_secs(20),
    };
    let started = Instant::now();
    let mut answers = String::new();
    if !case.requests.is_empty() {
        for request in &case.requests {
            answers += &ask(&mut child, &port, request, patience)?;
        }
        child.kill()?;
    }
    let exit = loop {
        if let Some(status) = child.try_wait()? {
            // A server is stopped, not finished, so how it ended says nothing.
            break Some(if answers.is_empty() { status.code().unwrap_or(-1) } else { 0 });
        }
        if started.elapsed() > patience {
            child.kill()?;
            child.wait()?;
            break None;
        }
        thread::sleep(Duration::from_millis(2));
    };

    let mask = |text: Vec<u8>| {
        let text = String::from_utf8_lossy(&text).replace("\r\n", "\n");
        let text = text.replace(&*directory.to_string_lossy(), "<dir>");
        mask_version(&mask_time(&text.replace(&port, "<port>").replace(&busy_port, "<port>")))
    };
    Ok(Outcome {
        out: mask(out.join().expect("reading does not panic")) + &answers,
        err: mask(err.join().expect("reading does not panic")),
        exit,
    })
}

/// Listens the way a server does: on every address, IPv6 where there is any.
fn listen() -> io::Result<TcpListener> {
    TcpListener::bind("[::]:0").or_else(|_| TcpListener::bind("0.0.0.0:0"))
}

/// Sends one request and describes the answer. The server may still be starting,
/// so a refused connection is tried again until patience runs out or it exits.
fn ask(server: &mut Child, port: &str, request: &str, patience: Duration) -> io::Result<String> {
    let started = Instant::now();
    let mut stream = loop {
        match TcpStream::connect(format!("localhost:{port}")) {
            Ok(stream) => break stream,
            Err(_) if started.elapsed() < patience && server.try_wait()?.is_none() => {
                thread::sleep(Duration::from_millis(10))
            }
            Err(why) => return Ok(format!("{request} -> {}\n", why.kind())),
        }
    };
    stream.set_read_timeout(Some(patience))?;
    let mut parts = request.splitn(3, ' ');
    let (method, path) = (parts.next().unwrap_or("GET"), parts.next().unwrap_or("/"));
    let body = parts.next().unwrap_or("");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: ghost.test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    // In one piece: a server can refuse the first line and hang up, and whatever
    // arrives after that resets the connection before the answer is read.
    stream.write_all(request.as_bytes())?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let answer = String::from_utf8_lossy(&answer);
    let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    let status = head.split_whitespace().nth(1).unwrap_or("no status");
    let end = if body.is_empty() || body.ends_with('\n') { "" } else { "\n" };
    Ok(format!("{method} {path} -> {status}\n{body}{end}"))
}

/// Heavy cases exhaust memory on purpose, so the ceiling is set below what the
/// machine has. Only Linux honours this limit.
fn limited(binary: &Path, heavy: bool) -> Command {
    if !heavy || !cfg!(target_os = "linux") {
        return Command::new(binary);
    }
    let mut command = Command::new("sh");
    command.args(["-c", "ulimit -v 4000000; exec \"$0\" \"$@\""]).arg(binary);
    command
}

fn collect(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir(&target)?;
            copy(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// `{{repeat 3 x}}` writes `xxx`, for programs too large to keep in a file.
pub fn expand(program: &str) -> String {
    let mut out = String::new();
    let mut rest = program;
    while let Some((before, after)) = rest.split_once("{{repeat ") {
        let Some((inside, after)) = after.split_once("}}") else { break };
        let Some((count, text)) = inside.split_once(' ') else { break };
        let Ok(count) = count.parse() else { break };
        out.push_str(before);
        out.push_str(
            &text
                .replace("\\n", "\n")
                .replace("\\0", "\0")
                .replace("\\ufeff", "\u{feff}")
                .repeat(count),
        );
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `-t` reports a duration, which is never the same twice.
fn mask_time(text: &str) -> String {
    const LABEL: &str = "(executed in: ";
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        match line
            .split_once(LABEL)
            .and_then(|(before, rest)| Some((before, rest.split_once(')')?)))
        {
            Some((before, (_, after))) => out.extend([before, LABEL, "<time>)", after]),
            None => out.push_str(line),
        }
    }
    out
}

/// The REPL and `-v` print a version, which is not what a case is about.
fn mask_version(text: &str) -> String {
    let masked = |line: &str| match line.trim_end() {
        banner if banner.starts_with("Ghost (") && banner.ends_with(')') => {
            Some("Ghost (<version>)\n")
        }
        // As the example `ada` greets.
        line if line.starts_with("  Ghost: v") => Some("  Ghost: v<version>\n"),
        version if version.strip_prefix("ghost ")?.starts_with(|c: char| c.is_ascii_digit()) => {
            Some("ghost <version>\n")
        }
        _ => None,
    };
    text.split_inclusive('\n').map(|line| masked(line).unwrap_or(line)).collect()
}

/// Why an outcome is not what the case asks for, or `None` if it is.
pub fn judge(case: &Case, outcome: &Outcome, implementation: Implementation) -> Option<String> {
    let Some(go) = &case.go else {
        return compare(&case.expected, outcome);
    };
    if implementation == Implementation::Rust {
        return compare(&case.expected, outcome);
    }
    let problem = match go {
        GoBehaviour::Prints(expected) => compare(expected, outcome),
        GoBehaviour::Crashes => (!outcome.err.contains("fatal error:"))
            .then(|| format!("expected Go to crash\n{}", describe(outcome))),
        GoBehaviour::Hangs => {
            outcome.exit.map(|_| format!("expected no answer\n{}", describe(outcome)))
        }
        GoBehaviour::Varies => None,
    };
    if problem.is_some() || *go == GoBehaviour::Varies {
        return problem;
    }
    compare(&case.expected, outcome).is_none().then(|| {
        "Go already does what Rust should, so this is not a divergence: remove the ledger entry"
            .into()
    })
}

/// Whether the Rust implementation stopped at something it says it lacks. That is
/// a gap, which the plan knows about, and not a wrong answer.
pub fn is_unfinished(outcome: &Outcome) -> bool {
    outcome.err.starts_with("internal error: ")
        && outcome.err.lines().next().is_some_and(|line| line.contains(" is not in the Rust "))
        || outcome.err.starts_with("usage: ghost <file>")
}

fn compare(expected: &Expectation, outcome: &Outcome) -> Option<String> {
    let mut problems = Vec::new();
    let mut text = |what: &str, want: &str, got: &str| {
        if want != got {
            problems.push(format!("{what} differs\n{}", difference(want, got)));
        }
    };

    text("stdout", expected.out.as_ref().map_or("", |t| &t.0), &outcome.out);
    match &expected.report {
        None => text("stderr", "", &outcome.err),
        Some(Report::Exact(want)) => text("stderr", &want.0, &outcome.err),
        Some(Report::Fault(want)) => {
            let got = headline(&outcome.err);
            let kind = got.split_once(" at ").map_or(&*got, |(kind, _)| kind);
            text("fault", want, if want.contains(" at ") { &got } else { kind });
        }
    }
    if outcome.exit != Some(expected.exit_code()) {
        let got = outcome.exit.map_or("no answer in time".into(), |code| code.to_string());
        problems.push(format!("exit code: expected {}, got {got}", expected.exit_code()));
    }
    (!problems.is_empty()).then(|| problems.join("\n"))
}

/// The kind and position of a rendered fault: `type error at 2:8`.
pub fn headline(report: &str) -> String {
    let mut lines = report.lines();
    let kind = lines.next().and_then(|line| line.split_once(':')).map_or("", |(kind, _)| kind);
    let place = lines
        .next()
        .and_then(|line| line.trim_start().strip_prefix("--> "))
        .and_then(|place| place.split_once(':'));
    match place {
        Some(("main.gs", place)) => format!("{kind} at {place}"),
        Some((file, place)) => format!("{kind} at {file}:{place}"),
        None => kind.to_string(),
    }
}

fn difference(want: &str, got: &str) -> String {
    let shown = |mark: char, text: &str| -> String {
        let mut lines: Vec<String> =
            text.lines().take(12).map(|l| format!("    {mark} {l}\n")).collect();
        if text.lines().count() > lines.len() {
            lines.push(format!("    {mark} ...\n"));
        }
        if !text.is_empty() && !text.ends_with('\n') && text.contains('\n') {
            lines.push(format!("    {mark} (no newline at the end)\n"));
        }
        lines.concat()
    };
    format!("{}{}", shown('-', want), shown('+', got)).trim_end().to_string()
}

fn describe(outcome: &Outcome) -> String {
    difference("", &format!("{}{}", outcome.out, outcome.err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_are_expanded() {
        assert_eq!(expand("x = {{repeat 3 (}}1\n"), "x = (((1\n");
        assert_eq!(expand("{{repeat 2 // c\\n}}y"), "// c\n// c\ny");
        assert_eq!(expand("a = {b: 1}\n"), "a = {b: 1}\n");
    }

    #[test]
    fn a_report_is_reduced_to_kind_and_position() {
        assert_eq!(headline("type error: no\n --> main.gs:2:8\n  |\n"), "type error at 2:8");
        assert_eq!(
            headline("name error: no\n  --> sub/a.gs:12:3\n"),
            "name error at sub/a.gs:12:3"
        );
        assert_eq!(headline("internal error: no\n"), "internal error");
    }

    #[test]
    fn versions_are_masked() {
        assert_eq!(mask_version("Ghost (1.0.0-beta.3)\nhi\n"), "Ghost (<version>)\nhi\n");
        assert_eq!(mask_version("ghost 1.0.0\nghost town\n"), "ghost <version>\nghost town\n");
    }

    #[test]
    fn durations_are_masked() {
        assert_eq!(mask_time("a\n(executed in: 1.5ms)\n"), "a\n(executed in: <time>)\n");
    }

    #[test]
    fn a_fixed_divergence_is_reported() {
        let mut case = Case { ledger: vec!["L1".into()], ..Case::default() };
        case.go = Some(GoBehaviour::Prints(Expectation::default()));
        let outcome = Outcome { out: String::new(), err: String::new(), exit: Some(0) };
        assert!(
            judge(&case, &outcome, Implementation::Go).unwrap().contains("remove the ledger entry")
        );
        assert!(judge(&case, &outcome, Implementation::Rust).is_none());
    }
}
