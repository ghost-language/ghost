//! Running one program and comparing what it did.

use crate::case::{Case, Report};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

pub struct Outcome {
    pub out: String,
    pub err: String,
    /// `None` when the program had to be stopped.
    pub exit: Option<i32>,
}

/// A directory that goes away with the case that used it.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> io::Result<Self> {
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

/// Writes the files of a case into a folder.
pub fn lay_out(root: &Path, case: &Case, directory: &Path, ports: [&str; 2]) -> io::Result<()> {
    if let Some(source) = &case.copy {
        copy(&root.join(source), directory)?;
    }
    if !case.program.is_empty() {
        let program = expand(&case.program);
        let program = program.replace("{{port}}", ports[0]).replace("{{busy-port}}", ports[1]);
        fs::write(directory.join("main.gs"), program)?;
    }
    for (path, content) in &case.files {
        let path = directory.join(path);
        fs::create_dir_all(path.parent().unwrap_or(directory))?;
        fs::write(path, content)?;
    }
    Ok(())
}

/// Where programs are found, so that a case can start `ghost` and nothing else that may not
/// be there.
fn path_with(binary: &Path) -> io::Result<std::ffi::OsString> {
    let folder = binary.canonicalize()?.parent().map(Path::to_owned).unwrap_or_default();
    // Windows writes these in a way that not all of it understands.
    let folder = folder.to_string_lossy().trim_start_matches(r"\\?\").to_owned();
    let others = std::env::var_os("PATH").unwrap_or_default();
    let all = std::iter::once(folder.into()).chain(std::env::split_paths(&others));
    std::env::join_paths(all).map_err(io::Error::other)
}

pub fn run(binary: &Path, root: &Path, case: &Case) -> io::Result<Outcome> {
    let scratch = Scratch::new()?;
    let port = free_port()?.to_string();
    // This one stays held until the program has finished with it.
    let busy = listen(0)?;
    let busy_port = busy.local_addr()?.port().to_string();
    let directory = &scratch.0;

    lay_out(root, case, directory, [&port, &busy_port])?;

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
            ["PATH", "HOME", "SystemRoot", "TEMP", "TMP"].iter().any(|kept| {
                // Windows does not care how they are written, and shells differ.
                name == *kept || cfg!(windows) && name.eq_ignore_ascii_case(kept)
            })
        }))
        .env("PATH", path_with(binary)?)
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

    let patience = Duration::from_secs(if case.heavy { 60 } else { 20 });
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
        let mut text = mask_directory(&text, &directory.to_string_lossy());
        for (name, port) in [("{{port}}", &port), ("{{busy-port}}", &busy_port)] {
            if case.program.contains(name) {
                text = mask_number(&text, port);
            }
        }
        mask_version(&mask_time(&text))
    };
    Ok(Outcome {
        out: mask(out.join().expect("reading does not panic")) + &answers,
        err: mask(err.join().expect("reading does not panic")),
        exit,
    })
}

/// Listens the way a server does: on every address, IPv6 where there is any.
fn listen(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind(("::", port)).or_else(|_| TcpListener::bind(("0.0.0.0", port)))
}

/// A port that stays free until the program listens on it. Every system gives out ports above
/// these to whoever asks for any, so that no other case can come by one of them, and no two cases
/// are given the same.
fn free_port() -> io::Result<u16> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..10_000 {
        let next = u64::from(std::process::id()) + NEXT.fetch_add(1, Ordering::Relaxed);
        let port = 20_000 + (next % 10_000) as u16;
        if listen(port).is_ok() {
            return Ok(port);
        }
    }
    Err(io::Error::other("no port is free"))
}

/// Sends one request and describes the answer. The server may still be starting,
/// so a refused connection is tried again until patience runs out or it exits.
fn ask(server: &mut Child, port: &str, request: &str, patience: Duration) -> io::Result<String> {
    let started = Instant::now();
    let mut stream = loop {
        match TcpStream::connect(format!("127.0.0.1:{port}")) {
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
    // Those around the pieces of an answer, which a file with cases can't have.
    let body = body.replace("\r\n", "\n");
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

/// Where a case ran, which is never the same twice. What follows it is written
/// with `/`, and Windows leaves out the start that a resolved path has there.
fn mask_directory(text: &str, directory: &str) -> String {
    let mut parts = text.split(directory.trim_start_matches(r"\\?\"));
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let end = part.find(|c: char| c.is_whitespace() || c == ':').unwrap_or(part.len());
        out.extend(["<dir>", &part[..end].replace('\\', "/"), &part[end..]]);
    }
    out
}

/// Hides a port, but not where its digits are only part of a longer number.
fn mask_number(text: &str, number: &str) -> String {
    let (mut masked, mut last) = (String::new(), 0);
    let is_digit = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_digit);
    for (at, _) in text.match_indices(number) {
        let end = at + number.len();
        let before = at.checked_sub(1).and_then(|before| text.as_bytes().get(before));
        if !is_digit(before) && !is_digit(text.as_bytes().get(end)) {
            masked += &text[last..at];
            masked += "<port>";
            last = end;
        }
    }
    masked + &text[last..]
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

/// The REPL, `-v` and the help print a version, which is not what a case is about.
fn mask_version(text: &str) -> String {
    let masked = |line: &str| match line.trim_end() {
        banner if banner.starts_with("Ghost (") && banner.ends_with(')') => {
            Some("Ghost (<version>)\n")
        }
        line if line.starts_with("  ghost ")
            && line.contains('.')
            && line.split(' ').count() == 4 =>
        {
            Some("  ghost <version>\n")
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
pub fn judge(case: &Case, outcome: &Outcome) -> Option<String> {
    let expected = &case.expected;
    let out = case.windows.as_ref().filter(|_| cfg!(windows)).or(expected.out.as_ref());
    let mut problems = Vec::new();
    let mut text = |what: &str, want: &str, got: &str| {
        if want != got {
            problems.push(format!("{what} differs\n{}", difference(want, got)));
        }
    };

    text("stdout", out.map_or("", |t| &t.0), &outcome.out);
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
    fn the_directory_is_masked() {
        assert_eq!(mask_directory("open /tmp/x/a/b: no", "/tmp/x"), "open <dir>/a/b: no");
        assert_eq!(
            mask_directory("at C:\\t\\d\\e: a\\b C:\\t", r"\\?\C:\t"),
            "at <dir>/d/e: a\\b <dir>"
        );
    }

    #[test]
    fn ports_are_masked_but_not_inside_other_numbers() {
        assert_eq!(mask_number("on 41681: :41681", "41681"), "on <port>: :<port>");
        let decimal = "-0.9838941681774888 416810";
        assert_eq!(mask_number(decimal, "41681"), decimal);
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
}
