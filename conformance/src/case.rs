//! The case file format: parsing it, and writing it back unchanged.
//!
//! See `conformance/README.md` for the format itself.

use std::fmt::Write;

/// Everything one run of a program is expected to do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Expectation {
    pub out: Option<Text>,
    pub report: Option<Report>,
    pub exit: Option<i32>,
}

/// What is expected on standard error.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    /// The whole text, exactly.
    Exact(Text),
    /// The kind of a fault whose wording is not settled yet, and its position if
    /// that is: `type error at 2:8`.
    Fault(String),
}

/// Output, remembering whether its last line ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Text(pub String);

/// What Go does where it is known to be wrong.
#[derive(Clone, Debug, PartialEq)]
pub enum GoBehaviour {
    Prints(Expectation),
    /// Dies with a Go runtime error.
    Crashes,
    /// Does not finish.
    Hangs,
    /// Gives a different answer from run to run.
    Varies,
}

#[derive(Clone, Debug, Default)]
pub struct Case {
    pub name: String,
    /// Entries in the bug ledger, `RUST.md` section 4.
    pub ledger: Vec<String>,
    pub notes: Vec<String>,
    pub program: String,
    pub files: Vec<(String, String)>,
    pub copy: Option<String>,
    pub args: Option<Vec<String>>,
    pub stdin: Option<String>,
    pub heavy: bool,
    /// Requests to send once the program is serving, such as `GET /path`.
    pub requests: Vec<String>,
    pub expected: Expectation,
    pub go: Option<GoBehaviour>,
}

#[derive(Debug, Default)]
pub struct CaseFile {
    pub header: String,
    pub cases: Vec<Case>,
}

impl Expectation {
    /// A run that reports a fault exits with 1 unless the case says otherwise.
    pub fn exit_code(&self) -> i32 {
        self.exit.unwrap_or(i32::from(self.report.is_some()))
    }

    pub fn exact(out: String, err: String, exit: i32) -> Self {
        let mut expected = Expectation {
            out: (!out.is_empty()).then_some(Text(out)),
            report: (!err.is_empty()).then_some(Report::Exact(Text(err))),
            exit: None,
        };
        if expected.exit_code() != exit {
            expected.exit = Some(exit);
        }
        expected
    }
}

fn is_marker(line: &str) -> bool {
    ["=== ", "+++ ", "--- "].iter().any(|m| line.starts_with(m))
}

pub fn parse(source: &str) -> Result<CaseFile, String> {
    let mut file = CaseFile::default();
    let lines: Vec<&str> = source.lines().collect();
    let mut index = lines.iter().position(|line| line.starts_with("=== ")).unwrap_or(lines.len());

    for line in &lines[..index] {
        let _ = writeln!(file.header, "{line}");
    }

    while index < lines.len() {
        let at = index + 1;
        let marker = lines[index];
        index += 1;
        let start = index;
        while index < lines.len() && !is_marker(lines[index]) {
            index += 1;
        }
        let mut end = index;
        // The blank line before the next case separates the two.
        let last = index == lines.len() || lines[index].starts_with("=== ");
        if last && end > start && lines[end - 1].is_empty() {
            end -= 1;
        }
        let body: String = lines[start..end].iter().map(|l| format!("{l}\n")).collect();
        section(&mut file, marker, body).map_err(|why| format!("line {at}: {why}"))?;
    }

    for case in &file.cases {
        if case.ledger.is_empty() != case.go.is_none() {
            return Err(format!(
                "`{}`: a case needs a ledger entry and a `go` section together, or neither",
                case.name
            ));
        }
    }

    Ok(file)
}

fn section(file: &mut CaseFile, marker: &str, body: String) -> Result<(), String> {
    if let Some(title) = marker.strip_prefix("=== ") {
        let (name, ledger) = match title.split_once(" [") {
            Some((name, rest)) => {
                let ids = rest.strip_suffix(']').ok_or("expected `]` after the ledger entries")?;
                (name, ids.split_whitespace().map(String::from).collect())
            }
            None => (title, Vec::new()),
        };
        if file.cases.iter().any(|case| case.name == name) {
            return Err(format!("there are two cases called `{name}`"));
        }
        file.cases.push(Case { name: name.into(), ledger, program: body, ..Case::default() });
        return Ok(());
    }

    let case = file.cases.last_mut().ok_or("a section before the first case")?;

    if let Some(path) = marker.strip_prefix("+++ ") {
        case.files.push((path.into(), body));
        return Ok(());
    }

    let directive = marker.strip_prefix("--- ").unwrap_or(marker);
    let (word, rest) = directive.split_once(' ').unwrap_or((directive, ""));

    match word {
        "note" => case.notes.push(rest.into()),
        "copy" => case.copy = Some(rest.into()),
        "args" => case.args = Some(rest.split_whitespace().map(String::from).collect()),
        "stdin" => case.stdin = Some(body),
        "heavy" => case.heavy = true,
        "request" => case.requests.push(rest.into()),
        "go" => {
            let (word, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            match word {
                "crashes" => case.go = Some(GoBehaviour::Crashes),
                "hangs" => case.go = Some(GoBehaviour::Hangs),
                "varies" => case.go = Some(GoBehaviour::Varies),
                // Prints nothing, successfully.
                "silent" => case.go = Some(GoBehaviour::Prints(Expectation::default())),
                _ => {
                    let go = case.go.get_or_insert(GoBehaviour::Prints(Expectation::default()));
                    let GoBehaviour::Prints(expected) = go else {
                        return Err("Go cannot both print something and do something else".into());
                    };
                    expect(expected, word, rest, body)?;
                }
            }
        }
        _ => expect(&mut case.expected, word, rest, body)?,
    }
    Ok(())
}

fn expect(expected: &mut Expectation, word: &str, rest: &str, body: String) -> Result<(), String> {
    let text = |mut body: String| {
        if rest == "(no newline)" {
            body.pop();
        }
        Text(body)
    };
    match word {
        "out" => expected.out = Some(text(body)),
        "err" => expected.report = Some(Report::Exact(text(body))),
        "fault" => expected.report = Some(Report::Fault(rest.into())),
        "exit" => expected.exit = Some(rest.parse().map_err(|_| "expected an exit code")?),
        _ => return Err(format!("unknown section `{word}`")),
    }
    Ok(())
}

pub fn write(file: &CaseFile) -> Result<String, String> {
    let mut out = file.header.clone();
    for (index, case) in file.cases.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let ledger = if case.ledger.is_empty() {
            String::new()
        } else {
            format!(" [{}]", case.ledger.join(" "))
        };
        let _ = writeln!(out, "=== {}{ledger}", case.name);
        body(&mut out, &case.program)?;
        for (path, content) in &case.files {
            let _ = writeln!(out, "+++ {path}");
            body(&mut out, content)?;
        }
        for note in &case.notes {
            let _ = writeln!(out, "--- note {note}");
        }
        if let Some(directory) = &case.copy {
            let _ = writeln!(out, "--- copy {directory}");
        }
        if let Some(args) = &case.args {
            let _ = writeln!(out, "{}", format!("--- args {}", args.join(" ")).trim_end());
        }
        if let Some(stdin) = &case.stdin {
            out.push_str("--- stdin\n");
            body(&mut out, stdin)?;
        }
        if case.heavy {
            out.push_str("--- heavy\n");
        }
        for request in &case.requests {
            let _ = writeln!(out, "--- request {request}");
        }
        expectation(&mut out, "", &case.expected)?;
        match &case.go {
            None => {}
            Some(GoBehaviour::Crashes) => out.push_str("--- go crashes\n"),
            Some(GoBehaviour::Hangs) => out.push_str("--- go hangs\n"),
            Some(GoBehaviour::Varies) => out.push_str("--- go varies\n"),
            Some(GoBehaviour::Prints(expected)) if *expected == Expectation::default() => {
                out.push_str("--- go silent\n");
            }
            Some(GoBehaviour::Prints(expected)) => expectation(&mut out, "go ", expected)?,
        }
    }
    Ok(out)
}

fn expectation(out: &mut String, prefix: &str, expected: &Expectation) -> Result<(), String> {
    let mut text = |word: &str, text: &Text| {
        let complete = text.0.ends_with('\n') || text.0.is_empty();
        let flag = if complete { "" } else { " (no newline)" };
        let _ = writeln!(out, "--- {prefix}{word}{flag}");
        body(out, &text.0)?;
        if !complete {
            out.push('\n');
        }
        Ok::<_, String>(())
    };
    if let Some(expected) = &expected.out {
        text("out", expected)?;
    }
    if let Some(Report::Exact(expected)) = &expected.report {
        text("err", expected)?;
    }
    if let Some(Report::Fault(expected)) = &expected.report {
        let _ = writeln!(out, "--- {prefix}fault {expected}");
    }
    if let Some(code) = expected.exit {
        let _ = writeln!(out, "--- {prefix}exit {code}");
    }
    Ok(())
}

fn body(out: &mut String, text: &str) -> Result<(), String> {
    if let Some(line) = text.lines().find(|line| is_marker(line)) {
        return Err(format!("`{line}` would be read back as a marker"));
    }
    out.push_str(text);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
About this file.

=== first
x = 1

console.log(x)
--- out
1

=== second [L1 L2]
import \"a\"
+++ a.gs
v = 1
--- note why it matters
--- args -t main.gs
--- out (no newline)
partial
--- fault type error at 2:8
--- go err
type error: old
--- go exit 3

=== third [C1]
f()
--- heavy
--- fault value error at 1:1
--- go crashes
";

    #[test]
    fn a_file_survives_being_read_and_written() {
        let file = parse(SAMPLE).unwrap();
        assert_eq!(write(&file).unwrap(), SAMPLE);
    }

    #[test]
    fn sections_land_where_they_belong() {
        let file = parse(SAMPLE).unwrap();
        let second = &file.cases[1];
        assert_eq!(second.ledger, ["L1", "L2"]);
        assert_eq!(second.files, [("a.gs".into(), "v = 1\n".into())]);
        assert_eq!(second.expected.out, Some(Text("partial".into())));
        assert_eq!(second.expected.exit_code(), 1);
        assert_eq!(file.cases[0].program, "x = 1\n\nconsole.log(x)\n");
    }

    #[test]
    fn a_ledger_entry_needs_the_old_behaviour() {
        assert!(parse("=== a [L1]\nx\n--- out\n1\n").is_err());
        assert!(parse("=== a\nx\n--- out\n1\n--- go out\n2\n").is_err());
    }
}
