//! Turning programs from before 1.0 into ones that say `let`.

use ghost_lang::color::Profile;
use ghost_lang::convert::convert;

fn converted(text: &str) -> String {
    convert("main.gs", text, false, Profile::Plain).unwrap().text
}

fn check(table: &[(&str, &str)]) {
    for (before, after) in table {
        assert_eq!(converted(before), *after);
        // What is new already stays as it is.
        assert_eq!(converted(after), *after);
    }
}

#[test]
fn the_first_assignment_declares() {
    check(&[
        ("x = 1\nx = 2\n", "let x = 1;\nx = 2;\n"),
        ("x = 1 y = x // both", "let x = 1; let y = x; // both"),
        ("if (a) { x = 1 }\nx = 2", "if (a) { let x = 1; }\nlet x = 2;"),
        ("x = 1\nif (a) { x = 2 }", "let x = 1;\nif (a) { x = 2; }"),
        ("[a, b] = c\n{a, d: b} = e", "let [a, b] = c;\n{a, d: b} = e;"),
        ("a = 1; [a, b] = c", "let a = 1; let b; [a, b] = c;"),
        ("for (i = 0; i < 2; i++) { i = 5 }", "for (let i = 0; i < 2; i++) { i = 5; }"),
        ("for (k, v in m) { v = k }", "for (let k, v in m) { v = k; }"),
        ("a.b = 1\nx += 1", "a.b = 1;\nx += 1;"),
    ]);
}

#[test]
fn a_function_changes_what_is_around_it() {
    check(&[
        (
            "n = 0\nfunction f(a) { a = 1; n = 2; m = 3 }",
            "let n = 0;\nfunction f(a) { a = 1; n = 2; let m = 3; }",
        ),
        // It runs later, when there is an `n`.
        ("function f() { n = 2 }\nn = 0\nf()", "function f() { n = 2; }\nlet n = 0;\nf();"),
        ("import \"lib\"\nlib = 1", "import \"lib\";\nlib = 1;"),
        ("class A { x = 1 f() { x = 2 } }", "class A { x = 1; f() { let x = 2; } }"),
    ]);
}

#[test]
fn what_1_0_took_out_is_written_the_new_way() {
    check(&[
        ("class A {\n\tfunction  f() { }\n\tg() { }\n}", "class A {\n\tf() { }\n\tg() { }\n}"),
        ("import a, b as c from \"x\"", "import { a, b as c } from \"x\";"),
        (
            "import a from 'x'\nimport b, { c } from 'x'",
            "import { a } from 'x';\nimport b, { c } from 'x';",
        ),
        ("import a, b, from 'x'", "import { a, b, } from 'x';"),
        ("import * from 'x'", "import * from 'x';"),
        (r#"f("C:\users", `\u ${"\u00e9"}`)"#, r#"f("C:\\users", `\\u ${"\\u00e9"}`);"#),
        (r#"f("\u{e9} \\u \d")"#, r#"f("\u{e9} \\u \d");"#),
        ("function f() { let g = function() { }; }", "function f() { let g = function() { }; }"),
    ]);
}

#[test]
fn a_block_on_one_line_keeps_its_answer_bare() {
    check(&[
        ("f = function(x) { x * 2 }", "let f = function(x) { x * 2 };"),
        ("f(function() { g() })", "f(function() { g(); });"),
        ("v = if (a) {\n\t1\n} else { 2 }", "let v = if (a) {\n\t1;\n} else { 2 };"),
    ]);
}

#[test]
fn an_imported_file_offers_what_it_declares() {
    let text = "import \"a/b\"\nx = 1\nx = 2\nfunction f() {}\nclass C {}\nf()\n";
    let shared = convert("lib.gs", text, true, Profile::Plain).unwrap();
    assert_eq!(shared.imports, ["a/b"]);
    assert_eq!(
        shared.text,
        "import \"a/b\";\nexport let x = 1;\nx = 2;\nexport function f() {}\nexport class C {}\nf();\n"
    );
    // One that marks some of it meant to keep the rest.
    let some = convert("lib.gs", "export a = 1\nb = 2", true, Profile::Plain).unwrap();
    assert_eq!(some.text, "export let a = 1;\nlet b = 2;");
}

#[test]
fn what_is_not_a_program_is_reported() {
    let report = convert("main.gs", "x = )", false, Profile::Plain).unwrap_err();
    assert!(report.contains("main.gs:1:5"), "{report}");
}
