//! What `ghost:terminal` draws where there is colour. Everywhere else, the cases in
//! `conformance/` say what it draws.

use ghost_lang::Interpreter;
use ghost_lang::color::{Palette, Profile};
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;

#[derive(Clone, Default)]
struct Output(Rc<RefCell<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What a program prints on a terminal with so many colours, with `\e` for each escape.
fn shown(palette: Palette, program: &str) -> String {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    ghost.set_profile(Profile::Colored);
    ghost.set_palette(palette);
    let names = "Box, Column, Overlay, Row, Text, bars, bullets, code, gradient, markdown, measure, meter, \
                 pixels, strip, style, table, tree, truncate, wrap";
    let program = format!("import {{ {names} }} from \"ghost:terminal\";\n{program}");
    ghost.run("main.gs", &program).unwrap_or_else(|faults| panic!("{faults:?}"));
    let text = String::from_utf8(output.0.take()).unwrap();
    text.trim_end_matches('\n').replace('\x1b', "\\e")
}

#[test]
fn a_style_says_how_a_text_looks() {
    for (program, expected) in [
        ("console.log(style({ color: \"red\" })(\"x\"));", r"\e[31mx\e[0m"),
        (
            "console.log(style({ color: \"gray\", background: \"brightRed\" })(1));",
            r"\e[90;101m1\e[0m",
        ),
        (
            "console.log(style({ bold: true, underline: true, dim: false })(\"x\"));",
            r"\e[1;4mx\e[0m",
        ),
        (
            "console.log(style({ italic: true, strike: true, reverse: true })(\"x\"));",
            r"\e[3;7;9mx\e[0m",
        ),
        ("console.log(style({})(\"x\"), style({ bold: true })(\"\"));", "x "),
        // Each line has its own.
        ("console.log(style({ bold: true })(\"a\\nb\"));", "\\e[1ma\\e[0m\n\\e[1mb\\e[0m"),
        // The outer one goes on after the inner one, which has the last word.
        (
            "const red = style({ color: \"red\", bold: true }), blue = style({ color: \"blue\" });
             console.log(red(`a${blue(\"b\")}c`));",
            r"\e[1;31ma\e[0;1;34mb\e[0;1;31mc\e[0m",
        ),
    ] {
        let program = program.replace(", blue =", "; const blue =");
        assert_eq!(shown(Palette::Full, &program), expected, "{program}");
    }
}

#[test]
fn colours_are_the_nearest_there_are() {
    let program = "console.log(style({ color: \"#ff7eb6\", background: \"#123\" })(\"x\"));";
    for (palette, expected) in [
        (Palette::Full, r"\e[38;2;255;126;182;48;2;17;34;51mx\e[0m"),
        (Palette::Many, r"\e[38;5;211;48;5;234mx\e[0m"),
        (Palette::Basic, r"\e[95;40mx\e[0m"),
    ] {
        assert_eq!(shown(palette, program), expected);
    }
    let program = "console.log(gradient(\"abc\", [\"#000\", \"#f00\", \"#fff\"]));";
    let expected = r"\e[38;2;0;0;0ma\e[0;38;2;255;0;0mb\e[0;38;2;255;255;255mc\e[0m";
    assert_eq!(shown(Palette::Full, program), expected);
}

#[test]
fn a_style_stays_in_its_block() {
    let program = "const red = style({ color: \"red\" });
        console.log(<Row gap={1}>{red(\"a\\nb\")}<>c</></Row>);
        console.log(<Box width={7} borderColor=\"blue\">{red(\"one two\")}</Box>);
        console.log(measure(red(\"abc\")), strip(red(\"abc\")).length());
        console.log(truncate(red(\"abcdef\"), 3), wrap(red(\"ab cd\"), 2));";
    let expected = [
        r"\e[31ma\e[0m c",
        r"\e[31mb\e[0m",
        r"\e[34m╭─────╮\e[0m",
        r"\e[34m│\e[0m \e[31mone\e[0m \e[34m│\e[0m",
        r"\e[34m│\e[0m \e[31mtwo\e[0m \e[34m│\e[0m",
        r"\e[34m╰─────╯\e[0m",
        "3 3",
        r"\e[31mab…\e[0m \e[31mab\e[0m",
        r"\e[31mcd\e[0m",
    ];
    assert_eq!(shown(Palette::Full, program), expected.join("\n"));
}

#[test]
fn parts_have_colours_of_their_own() {
    for (program, expected) in [
        ("console.log(bullets([\"a\"]));", r"\e[2m•\e[0m a"),
        ("console.log(bullets([\"a\"], { color: \"red\" }));", r"\e[31m•\e[0m a"),
        ("console.log(bars({ a: 1 }, { width: 5, color: \"red\" }));", r"a \e[31m█\e[0m 1"),
        ("console.log(tree({ a: [\"b\"] }));", "a\n\\e[2m╰ \\e[0mb"),
        ("console.log(table([{ a: 1 }], { border: \"none\" }));", "\\e[1ma\\e[0m\n1"),
        (
            "console.log(code(\"let a = 1;\"));",
            r"\e[35mlet\e[0m a \e[35m=\e[0m \e[36m1\e[0;2m;\e[0m",
        ),
        (
            "console.log(markdown(\"# A\\n**b** `c`\"));",
            "\\e[1;4;35mA\\e[0m\n\n\\e[1mb\\e[0m \\e[36mc\\e[0m",
        ),
        ("console.log(<Box background=\"red\" border=\"none\">a</Box>);", r"\e[41m a \e[0m"),
        (
            "console.log(meter(0.5, { width: 4, label: \"\", color: [\"#000\", \"#fff\"] }));",
            r"\e[38;2;0;0;0m━\e[0;38;2;54;54;54m━\e[0;2m━━\e[0m",
        ),
    ] {
        assert_eq!(shown(Palette::Full, program), expected, "{program}");
    }
}

#[test]
fn a_layout_paints_only_what_it_should() {
    for (program, expected) in [
        // A line under a text is not under the room around it, and the margin has no colour.
        (
            "{ underline: true, background: \"red\", padding: [0, 1], margin: { left: 1 } }",
            r" \e[41m \e[0;4;41ma\e[0;41m \e[0m",
        ),
        (
            "{ border: { left: \"|\" }, borderColor: \"blue\", color: \"red\" }",
            r"\e[34m|\e[0;31ma\e[0m",
        ),
        (
            "{ width: 3, fill: \".\", fillColor: \"red\", align: \"center\" }",
            r"\e[31m.\e[0ma\e[31m.\e[0m",
        ),
        ("{ width: 2, reverse: true }", r"\e[7ma \e[0m"),
        ("{ color: \"red\", title: \"no border\" }", r"\e[31ma\e[0m"),
    ] {
        let program = format!("console.log(style({program})(\"a\"));");
        assert_eq!(shown(Palette::Full, &program), expected, "{program}");
    }
    let program = "const red = style({ color: \"red\" });
        console.log(<Overlay>{red(\"abcde\")}<>X</></Overlay>);";
    assert_eq!(shown(Palette::Full, program), r"\e[31mab\e[0mX\e[31mde\e[0m");
}

#[test]
fn what_has_several_colours_gets_them() {
    for (program, expected) in [
        ("style({ color: 9, background: 200 })(1)", r"\e[91;48;5;200m1\e[0m"),
        // Downwards, and from one corner to the other.
        (
            "gradient(\"a\\nb\", [\"#000\", \"#fff\"], { angle: 90 })",
            "\\e[38;2;0;0;0ma\\e[0m\n\\e[38;2;255;255;255mb\\e[0m",
        ),
        (
            "pixels([[\"red\", null, 200], [\"blue\", 1, null]])",
            r"\e[31;44m▀\e[0;31m▄\e[0;38;5;200m▀\e[0m",
        ),
        (
            "table([[1]], { border: \"none\", style: () => ({ color: \"red\", bold: true }) })",
            r"\e[1;31m1\e[0m",
        ),
        ("tree({ a: [1] }, { color: (above) => { return \"red\"; } })", "a\n\\e[31m╰ \\e[0m1"),
        // A marker with a colour keeps it, and one without is dim.
        (
            "bullets([1], { marker: style({ color: \"red\" })(\"-\") + \"-\" })",
            r"\e[31m-\e[0;2m-\e[0m 1",
        ),
    ] {
        let shown = shown(Palette::Full, &format!("console.log({program});"));
        assert_eq!(shown, expected, "{program}");
    }
    // Around a border it ends where it began.
    let border = |turn: &str| {
        let options =
            format!("{{ borderColor: [\"red\", \"#00ff00\", \"red\"], borderTurn: {turn} }}");
        shown(Palette::Full, &format!("console.log(<Box {{...{options}}}>a</Box>);"))
    };
    assert_eq!(border("0"), border("1"));
    assert_ne!(border("0"), border("0.5"));
}

/// The same for the parts of apps.
#[test]
fn parts_of_apps_are_played() {
    let program = "
import { App, Column, List, Motion, Pages, simulate, Spinner, Table, Tabs, TextArea, TextField, Viewport } from \"ghost:terminal\";
class All extends App {
    parts = [
        new List([\"a\" + \"b\", \"c\"], { many: true, search: true }),
        new Table([{ a: 1 }, { a: 2 }]),
        new TextField({ width: 4, suggestions: [\"abcdef\"] }),
        new TextArea({ width: 6, height: 2 }),
        new Viewport(\"one two three\", { width: 6, height: 2 }),
        new Pages([1, 2, 3], { size: 1 }),
        new Tabs([\"x\", \"y\"], { width: 12 }),
        new Spinner({ frames: [\"*\"] }),
    ];
    key(key) { for (let part in this.parts) { part.key(key); } }
    view() { return (<Column>{this.parts}</Column>); }
}
const screen = simulate(new All(), { width: 20, height: 40 });
await screen.press(\"down\", \" \", \"a\", \"right\");
console.log(screen.text);
const motion = new Motion(0, { time: 0 });
motion.to(5);
console.log(motion.value);
";
    let expected = "/ a \n› ◯ ab\n  ╭───╮\n  │ a │\n  ├───┤\n  │ 1 │\n› │ 2 │\n  ╰───╯\n a \n a \n\n\
thre │\ne    ┃\n○ ● ○\n ╭───╮╭───╮\n │ x ││ y │\n─┴───┴┘   └─\n*\n5";
    assert_eq!(shown(Palette::Full, program), expected);
}

/// What an app holds has to be found by a collector that never rests, whoever plays it.
#[test]
fn apps_and_questions_are_played() {
    let program = "
import { App, ask, choose, progress, simulate } from \"ghost:terminal\";
class Names extends App {
    names = [];
    async key(key) {
        if (key == \"a\") { this.names.push(await ask(\"Who?\")); }
        if (key == \"q\") { this.quit(await choose(\"Which?\", this.names)); }
    }
    view() { return `${this.names}`; }
}
const screen = simulate(new Names(), { width: 30 });
for (let name in progress([\"Bo\", \"Al\"])) { await screen.press(\"a\"); await screen.type(name); await screen.press(\"enter\"); }
console.log(screen.text);
await screen.press(\"q\", \"l\", \"enter\");
console.log(screen.answer);";
    assert_eq!(shown(Palette::Basic, program), "[\"Bo\", \"Al\"]\nAl");
}
