//! What a report looks like.

use ghost_lang::color::Profile;
use ghost_lang::fault::{Fault, Frame, Kind};
use ghost_lang::source::{Position, Sources, Span};

/// A fault at the first place `marked` appears in `text`.
fn fault_at(text: &str, marked: &str) -> (Sources, Fault) {
    let mut sources = Sources::default();
    let source = sources.add("example.gs", text);
    let start = text.find(marked).unwrap();
    let position = Position { source, span: Span::new(start, start + marked.len()) };
    (sources, Fault::at(Kind::Type, position, "cannot do that"))
}

fn rendered(text: &str, marked: &str) -> String {
    let (sources, fault) = fault_at(text, marked);
    fault.render(&sources, Profile::Plain)
}

fn frame(name: Option<&str>, position: Option<Position>) -> Frame {
    Frame { name: name.map(String::from), position }
}

#[test]
fn everything_at_once() {
    let (sources, fault) = fault_at("x = 1\ntotal = count + true\n", "+");
    let position = fault.position;
    let fault = fault
        .with_help("both sides have to match")
        .with_frame(frame(Some("sum()"), position))
        .with_frame(frame(None, None));
    let expected = "\
type error: cannot do that
 --> example.gs:2:15
  |
2 | total = count + true
  |               ^
  |
  = in sum(), called at example.gs:2:15
  = in an anonymous function
  = help: both sides have to match";
    assert_eq!(fault.render(&sources, Profile::Plain), expected);
    assert_eq!(fault.summary(&sources), "example.gs:2:15: type error: cannot do that");
}

#[test]
fn the_gutter_is_as_wide_as_the_line_number() {
    let text = "\n".repeat(99) + "oops";
    assert_eq!(
        rendered(&text, "oops"),
        "type error: cannot do that\n   --> example.gs:100:1\n    |\n100 | oops\n    | ^^^^"
    );
}

#[test]
fn a_tab_takes_up_the_room_it_is_printed_with() {
    let report = rendered("\tif\tx", "x");
    // The column counts characters, and the caret lines up with what is shown.
    assert!(report.contains("example.gs:1:5"), "{report}");
    assert!(report.ends_with("1 |     if  x\n  |         ^"), "{report}");
}

#[test]
fn control_characters_are_shown_rather_than_sent() {
    let report = rendered("a\0\x1b[2Jb", "b");
    assert!(report.ends_with("1 | a␀␛[2Jb\n  |       ^"), "{report}");
}

#[test]
fn columns_count_characters_rather_than_bytes() {
    let report = rendered("名前 = 世界", "世界");
    assert!(report.contains("example.gs:1:6"), "{report}");
    assert!(report.ends_with("  |      ^^"), "{report}");
}

#[test]
fn a_long_line_is_shown_around_the_fault() {
    let text = "a".repeat(300) + "HERE" + &"b".repeat(300);
    let report = rendered(&text, "HERE");
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines[3].len(), "1 | ".len() + 96 + 2 * "...".len());
    assert_eq!(lines[3].find("HERE"), lines[4].find("^^^^"));

    // A marked part wider than the window is cut to it.
    let report = rendered(&text, &text);
    assert_eq!(report.lines().last().unwrap().matches('^').count(), 96);
}

#[test]
fn a_span_over_several_lines_marks_the_first() {
    let report = rendered("x = \"one\ntwo\"", "\"one\ntwo\"");
    assert!(report.ends_with("1 | x = \"one\n  |     ^^^^"), "{report}");
}

#[test]
fn windows_line_endings_are_not_part_of_the_line() {
    let report = rendered("one\r\ntwo\r\n", "one");
    assert!(report.ends_with("1 | one\n  | ^^^"), "{report}");
}

#[test]
fn a_byte_order_mark_does_not_shift_the_first_line() {
    let mut sources = Sources::default();
    let source = sources.add("example.gs", "\u{feff}x");
    let position = Position { source, span: Span::new(0, 1) };
    assert_eq!(sources.describe(position).unwrap(), "example.gs:1:1");
}

#[test]
fn a_fault_from_nowhere_has_no_location() {
    let sources = Sources::default();
    let fault = Fault::new(Kind::System, "the disk is full").with_help("delete something");
    assert_eq!(
        fault.render(&sources, Profile::Plain),
        "system error: the disk is full\n  = help: delete something"
    );
    assert_eq!(fault.summary(&sources), "system error: the disk is full");
}

#[test]
fn a_runaway_recursion_is_summed_up() {
    let mut fault = Fault::new(Kind::Value, "too deep");
    for _ in 0..9 {
        fault = fault.with_frame(frame(Some("f()"), None));
    }
    let sources = Sources::default();
    assert!(fault.render(&sources, Profile::Plain).ends_with("= and 1 more call"));
    let fault = fault.with_frame(frame(Some("f()"), None));
    assert!(fault.render(&sources, Profile::Plain).ends_with("= and 2 more calls"));
}

#[test]
fn colour_changes_nothing_but_the_colour() {
    let (sources, fault) = fault_at("a + b", "+");
    let fault = fault.with_help("try again").with_frame(frame(Some("f()"), None));
    let coloured = fault.render(&sources, Profile::Colored);
    assert!(coloured.starts_with("\x1b[1;31mtype error:\x1b[0m cannot do that\n"));

    let mut stripped = String::new();
    let mut parts = coloured.split("\x1b[");
    stripped += parts.next().unwrap();
    for part in parts {
        stripped += part.split_once('m').unwrap().1;
    }
    assert_eq!(stripped, fault.render(&sources, Profile::Plain));
}
