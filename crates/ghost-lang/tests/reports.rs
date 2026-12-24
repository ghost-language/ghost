//! What a report looks like.

use ghost_lang::Interpreter;
use ghost_lang::color::Profile;
use ghost_lang::fault::{Fault, Frame, Kind};
use ghost_lang::render::{Layout, Look};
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
    Frame::new(name.map(String::from), position)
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
fn a_runaway_recursion_is_folded_up() {
    let render = |names: &[&str]| {
        let fault = Fault::new(Kind::Overflow, "too deep");
        let fault =
            names.iter().fold(fault, |fault, name| fault.with_frame(frame(Some(name), None)));
        fault.render(&Sources::default(), Profile::Plain)
    };
    let mut names = vec!["f()"; 100];
    assert_eq!(
        render(&names),
        "stack overflow: too deep\n  = in f()\n  = the same call 99 more times"
    );
    // What came before it is shown too, the first call of all being the last.
    names.extend(["g()", "h()"]);
    assert!(render(&names).ends_with("the same call 99 more times\n  = in g()\n  = in h()"));

    let mut turns = ["a()", "b()"].repeat(50);
    let expected = "\n  = in a()\n  = in b()\n  = the same 2 calls 49 more times";
    assert!(render(&turns).ends_with(expected), "{}", render(&turns));
    // One that stopped halfway through a turn.
    turns.push("a()");
    turns.push("z()");
    let expected = "the same 2 calls 49 more times\n  = in a()\n  = in z()";
    assert!(render(&turns).ends_with(expected), "{}", render(&turns));

    // Two in a row are no pattern.
    assert!(render(&["f()", "f()"]).ends_with("\n  = in f()\n  = in f()"));
}

#[test]
fn a_long_list_of_calls_keeps_both_ends() {
    let mut fault = Fault::new(Kind::Value, "no");
    for number in 0..12 {
        fault = fault.with_frame(frame(Some(&format!("f{number}()")), None));
    }
    let report = fault.render(&Sources::default(), Profile::Plain);
    assert!(report.ends_with("= in f6()\n  = and 4 more calls\n  = in f11()"), "{report}");
}

// Drawn for a terminal

/// What a program reports in a terminal this wide, without colour.
fn drawn(width: usize, program: &str) -> String {
    let look = Look { layout: Layout::Drawn, profile: Profile::Plain, width };
    failing(program, look)
}

fn failing(program: &str, look: Look) -> String {
    let mut ghost = Interpreter::new(std::io::sink());
    let faults = ghost.run("main.gs", program).expect_err("it should fail");
    let report = ghost.render_all(&faults, look);
    // Nobody can see blanks at the end of a line.
    assert!(report.lines().all(|line| line.trim_end() == line), "{report}");
    report
}

#[test]
fn values_are_shown_where_they_were() {
    let program = "\
function total(price, count) {
    const label = \"each\";
    let subtotal = price * count;
    return subtotal + label;
}
total(12, 2);
";
    let expected = "\u{20}TYPE ERROR   Can't add a number and a string

  main.gs:4
  3 │   let subtotal = price * count;
  4 │   return subtotal + label;
    │          ───┬────   ──┬──
    │             │         ╰ string  \"each\"
    │             ╰ number  24

  Try  put it in a template
       return `${subtotal}${label}`;

  called from  total()  main.gs:6";
    assert_eq!(drawn(80, program), expected);
}

#[test]
fn a_value_that_is_null_is_traced_to_where_it_came_from() {
    let program = "\
const players = [];
let player = players.find(function (player) { return true; });

player.name;
";
    let expected = "\u{20}PROPERTY ERROR   `player` is null, so it has no `name`

  main.gs:4
  4 │   player.name;
    │   ~~~~~~

  `player` got its value here
  2 │   let player = players.find(function (player) { return true; });
    │                ───────────────────────┬────────────────────────
    │                                       ╰ null when nothing matches

  Help  check it first, as in `if (player != null) { … }`, or write
        `player?.name`";
    assert_eq!(drawn(80, program), expected);
}

#[test]
fn where_null_came_from_is_only_said_when_it_is_certain() {
    let origin = |program: &str| {
        let report = drawn(80, program);
        let heading = report.lines().find(|line| line.ends_with(" here"));
        heading.map(|line| line.trim().to_string())
    };
    let some = |text: &str| Some(text.to_string());

    assert_eq!(origin("let a; a.b;"), some("`a` was made here"));
    assert_eq!(origin("let a = null; a.b;"), some("`a` was made null here"));
    assert_eq!(origin("let a = [][0]; a.b;"), some("`a` got its value here"));
    assert_eq!(origin("function f(a) { a.b; } f(null);"), some("`a` was passed in here"));
    assert_eq!(
        origin("class C { constructor(a) { a.b; } } new C(null);"),
        some("`a` was passed in here")
    );
    // The nearer of two with one name.
    assert_eq!(origin("let a = 1; function f() { let a; a.b; } f();"), some("`a` was made here"));

    // It could have been changed since.
    assert_eq!(origin("let a; a = null; a.b;"), None);
    assert_eq!(origin("let a = 1; for (let i = 0; i < 1; i++) { a = null; } a.b;"), None);
    assert_eq!(origin("function f(a) { a = null; a.b; } f(1);"), None);
    // A function that is called through another name, or by a method.
    assert_eq!(origin("function f(a) { a.b; } const g = f; g(null);"), None);
    assert_eq!(origin("[null].map(function (a) { return a.b; });"), None);
    // A parameter of the function around the one that failed.
    assert_eq!(origin("function f(a) { function g(b) { a.b; } g(1); } f(null);"), None);
    // One of the same name that is not in reach.
    assert_eq!(origin("function f() { let a; } let b = {c: null}; b.c.d;"), None);
}

#[test]
fn a_template_is_offered_for_text_and_something_else() {
    let offered = |program: &str| {
        let report = drawn(80, program);
        let mut lines = report.lines().skip_while(|line| !line.contains("put it in a template"));
        lines.nth(1).map(|line| line.trim().to_string())
    };
    let some = |text: &str| Some(text.to_string());

    assert_eq!(offered("let n = 1; \"a: \" + n;"), some("let n = 1; `a: ${n}`;"));
    assert_eq!(offered("let n = 1;\n(\"a\" + n + \"b\").length();"), some("`a${n}b`.length();"));
    assert_eq!(offered("let n = 1;\nn + 1 + \" b\";"), some("`${n + 1} b`;"));
    assert_eq!(offered("let n = 1;\n\"\\t`\" + n;"), some("`${\"\\t`\"}${n}`;"));
    // Nobody wants to read `null` in a sentence, and there is no line to correct.
    assert_eq!(offered("let n;\n\"a: \" + n;"), None);
    assert_eq!(offered("let n = 1;\n\"a: \" +\nn;"), None);
}

#[test]
fn a_typo_says_what_was_meant_and_where_it_is() {
    let expected = "\u{20}NAME ERROR   There is no variable called `totl`

  main.gs:3
  2 │   if (true) {
  3 │       totl = 1;
    │       ~~~~
  4 │   }

  Did you mean `total`?  made on line 1";
    assert_eq!(drawn(80, "let total = 0;\nif (true) {\n    totl = 1;\n}\n"), expected);
}

#[test]
fn several_mistakes_are_one_list() {
    let expected = "\u{20}3 PROBLEMS   none of this has run

  main.gs
   ● 1:10  This statement has to end with `;`
   ●  2:9  `;` can't start an expression
   ● 11:2  `let` needs a name";
    let report = drawn(80, &format!("let a = 1\nlet b = ;{}\nlet;", "\n".repeat(8)));
    assert_eq!(report.lines().count(), expected.lines().count(), "{report}");
    assert_eq!(
        report.lines().take(5).collect::<Vec<_>>(),
        expected.lines().take(5).collect::<Vec<_>>()
    );
}

#[test]
fn calls_that_never_end_are_named() {
    let expected = "\u{20}STACK OVERFLOW   `walk()` never stops calling itself

  Help  check the condition that should end it

  called from
    walk()   main.gs:1
    ╰ the same call 4,094 more times
    walk()   main.gs:2";
    assert_eq!(drawn(80, "function walk() { return walk(); }\nwalk();"), expected);
    let both = drawn(80, "function a() { b(); }\nfunction b() { a(); }\na();");
    assert!(both.contains("`a()` never stop calling each other"), "{both}");
}

#[test]
fn a_narrow_window_is_enough() {
    let program = "let longest = \"some text that goes on\"; let other = 12; longest - other * 2;";
    for width in [30, 40, 60] {
        let report = drawn(width, program);
        let widest = report.lines().map(|line| line.chars().count()).max().unwrap();
        assert!(widest <= width, "{widest} in {width}:\n{report}");
        assert!(report.contains("longest - other"), "{report}");
    }
}

#[test]
fn marks_are_under_wide_characters() {
    let report = drawn(80, "let 名前 = 1; let é = \"b\"; 名前 - é;");
    let expected = "
  1 │   let 名前 = 1; let é = \"b\"; 名前 - é;
    │                              ─┬──   ┬
    │                               │     ╰ string  \"b\"
    │                               ╰ number  1";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn a_call_over_several_lines_shows_the_one_that_matters() {
    let program = "import \"ghost:math\";\nlet size = \"wide\";\nmath.max(\n    10,\n    size,\n);";
    let report = drawn(80, program);
    assert!(
        report.contains("\n  5 │   size,\n    │   ─┬──\n    │    ╰ string  \"wide\""),
        "{report}"
    );
}

#[test]
fn at_a_prompt_it_is_half_as_tall() {
    let look = Look { layout: Layout::Quiet, profile: Profile::Plain, width: 80 };
    let mut ghost = Interpreter::new(std::io::sink());
    ghost.evaluate("prompt", "let count = 24; let label = \"each\";").unwrap();
    let faults = ghost.evaluate("prompt", "count + label;").unwrap_err();
    let expected = "\
▌ type error
▌ Can't add a number and a string
▌
▌   count + label;
▌   24      \"each\"
▌
▌ → `${count}${label}`;";
    assert_eq!(ghost.render_all(&faults, look), expected);

    // Values that would run into each other get a row each.
    let faults = ghost.evaluate("prompt", "let a = [1, 2, 3]; let b = {}; a+b;").unwrap_err();
    let report = ghost.render_all(&faults, look);
    let expected = "
▌   let a = [1, 2, 3]; let b = {}; a+b;
▌                                    {}
▌                                  [1, 2, 3]";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn colour_changes_nothing_but_the_colour() {
    let programs = [
        "let a = 1; // a remark\nlet b = `x${a}`;\na - b;",
        "let a; a.b;",
        "function f() { f(); } f();",
        "let a = 1\nlet b = ;",
        "totl;",
    ];
    for program in programs {
        for layout in [Layout::Drawn, Layout::Quiet] {
            let look = Look { layout, profile: Profile::Colored, width: 80 };
            let coloured = failing(program, look);
            let mut stripped = String::new();
            let mut parts = coloured.split("\x1b[");
            stripped += parts.next().unwrap();
            for part in parts {
                stripped += part.split_once('m').unwrap().1;
            }
            // Code in a sentence has its colour instead of the quotes.
            let bare = |text: &str| text.replace(['`', ' '], "");
            let plain = failing(program, Look { profile: Profile::Plain, ..look });
            assert_eq!(bare(&stripped), bare(&plain));
        }
    }
}

#[test]
fn plain_reports_say_the_values_in_words() {
    let report = failing("let a = 1; let b = \"x\\ny\"; a - b;", Profile::Plain.into());
    let expected = "
  = `a` is the number 1
  = `b` is the string \"x\\ny\"";
    assert!(report.ends_with(expected), "{report}");
    let report = failing("let a; a.b;", Profile::Plain.into());
    assert!(report.contains("\n  = `a` was made at main.gs:1:5, without a value\n"), "{report}");
}

#[test]
fn what_caused_an_error_is_drawn_after_it() {
    let program = "class SaveError extends Error { }
function load() {
    try { missing(); } catch (error) { throw new SaveError(\"can't load\", error); }
}
load();";
    let expected = "\
\x20SaveError   Can't load

  main.gs:3
  2 │   function load() {
  3 │   …missing(); } catch (error) { throw new SaveError(\"can't load\", error);…
    │                                 ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  4 │   }

  called from  load()  main.gs:5

  Caused by a name error: there is no variable called `missing`
  main.gs:3
  3 │   try { missing(); } catch (error) { throw new SaveError(\"can't load\", er…
    │         ~~~~~~~";
    assert_eq!(drawn(80, program), expected);
}

#[test]
fn what_two_values_differ_in_is_listed() {
    let program = "const world = { size: 3, rooms: [{ name: \"hall\", doors: 2 }] };
assert world == { size: 4, rooms: [{ name: \"hall\", doors: 1 }], lit: true };";
    let expected = "\
\x20ASSERTION ERROR   `world` is not as it should be in 3 places

  main.gs:2
  1 │   const world = { size: 3, rooms: [{ name: \"hall\", doors: 2 }] };
  2 │   assert world == { size: 4, rooms: [{ name: \"hall\", doors: 1 }], lit: tr…
    │          ──┬──
    │            ╰ map  {size: 3, rooms: [{name: \"hall\", doors:…

  `world.size` is 3, not 4
  `world.rooms[0].doors` is 2, not 1
  `world.lit` is missing, and should be true";
    assert_eq!(drawn(80, program), expected);
}

#[test]
fn a_mark_can_be_on_a_blank_line() {
    let (sources, fault) = fault_at("    let x\n \n    y", " \n    y");
    for layout in [Layout::Drawn, Layout::Quiet] {
        let report = fault.render(&sources, Look { layout, profile: Profile::Plain, width: 80 });
        assert!(report.contains("Cannot do that"), "{report}");
    }
}
