//! Reports for other programs to read, which `ghost check --json` answers with.

use crate::fault::Fault;
use crate::interpreter::Tested;
use crate::source::{Position, Sources};

/// Faults for programs that read reports: `{"problems": […]}`, on one line. Lines and
/// columns count from one, and columns and lengths are in characters.
pub(crate) fn json(faults: &[Fault], sources: &Sources) -> String {
    object(&[("problems", problems(faults, sources))])
}

/// The same for the tests in a file.
pub(crate) fn tests_to_json(file: &str, found: &Tested, sources: &Sources) -> String {
    let tests = found.tests.iter().map(|test| {
        let mut fields = vec![
            ("name", quoted(&test.name)),
            ("passed", test.fault.is_none().to_string()),
            ("milliseconds", format!("{:.3}", test.time.as_secs_f64() * 1000.0)),
        ];
        if !test.printed.is_empty() {
            fields.push(("printed", quoted(&test.printed)));
        }
        fields.extend(test.fault.as_ref().map(|fault| ("problem", problem(fault, sources))));
        object(&fields)
    });
    object(&[
        ("file", quoted(file)),
        ("tests", list(tests)),
        ("skipped", found.skipped.to_string()),
        ("problems", problems(&found.faults, sources)),
    ])
}

fn problems(faults: &[Fault], sources: &Sources) -> String {
    list(faults.iter().map(|fault| problem(fault, sources)))
}

fn list(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(","))
}

fn problem(fault: &Fault, sources: &Sources) -> String {
    let mut fields = vec![("kind", quoted(&fault.label().to_string()))];
    fields.push(("message", quoted(&fault.message)));
    fields.extend(fault.position.and_then(|at| place(at, sources)).unwrap_or_default());
    fields.extend(fault.help.as_ref().map(|help| ("help", quoted(help))));
    if fault.differences.count > 0 {
        let sentences = fault.differences.sentences();
        fields.push(("differences", list(sentences.iter().map(|one| quoted(one)))));
    }
    let origin = fault.origin.as_ref().map(|origin| origin.label.position);
    if let Some(place) = origin.or(fault.meant).and_then(|at| place(at, sources)) {
        fields.push(("related", object(&place)));
    }
    object(&fields)
}

type Fields = Vec<(&'static str, String)>;

fn object(fields: &[(&str, String)]) -> String {
    let fields: Vec<_> = fields.iter().map(|(name, value)| format!("\"{name}\":{value}")).collect();
    format!("{{{}}}", fields.join(","))
}

fn place(position: Position, sources: &Sources) -> Option<Fields> {
    let place = sources.locate(position)?;
    Some(vec![
        ("file", quoted(place.name)),
        ("line", place.line.to_string()),
        ("column", place.column.to_string()),
        ("length", place.length.to_string()),
    ])
}

fn quoted(text: &str) -> String {
    let mut quoted = String::from('"');
    for character in text.chars() {
        match character {
            '"' | '\\' => quoted.extend(['\\', character]),
            '\n' => quoted.push_str("\\n"),
            '\0'..='\x1f' => quoted.push_str(&format!("\\u{:04x}", character as u32)),
            _ => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}
