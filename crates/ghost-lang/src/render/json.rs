//! Reports for other programs to read, which `ghost check --json` answers with.

use crate::fault::Fault;
use crate::source::{Position, Sources};

/// Faults for programs that read reports: `{"problems": […]}`, on one line. Lines and
/// columns count from one, and columns and lengths are in characters.
pub(crate) fn json(faults: &[Fault], sources: &Sources) -> String {
    let problems: Vec<String> = faults
        .iter()
        .map(|fault| {
            let mut fields = vec![("kind", quoted(&fault.label().to_string()))];
            fields.push(("message", quoted(&fault.message)));
            fields.extend(fault.position.and_then(|at| place(at, sources)).unwrap_or_default());
            fields.extend(fault.help.as_ref().map(|help| ("help", quoted(help))));
            let origin = fault.origin.as_ref().map(|origin| origin.label.position);
            if let Some(place) = origin.or(fault.meant).and_then(|at| place(at, sources)) {
                fields.push(("related", object(&place)));
            }
            object(&fields)
        })
        .collect();
    format!("{{\"problems\":[{}]}}", problems.join(","))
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
