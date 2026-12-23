//! Running programs that a file of cases cannot hold: enormous ones, endless
//! ones, and several in one interpreter.

use ghost_lang::color::Profile;
use ghost_lang::fault::Kind;
use ghost_lang::{Interpreter, Stopper};
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;
use std::thread;
use std::time::Duration;

/// Output that a test can read.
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

/// What a program prints, then its reports.
fn run(text: &str) -> String {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    let outcome = ghost.run("main.gs", text);
    let mut printed = String::from_utf8(output.0.take()).unwrap();
    for fault in outcome.err().iter().flatten() {
        printed += &ghost.render(fault, Profile::Plain);
    }
    printed
}

/// Runs something on the smallest stack a host is likely to have.
fn on_a_small_stack(work: impl FnOnce() + Send + 'static) {
    thread::Builder::new().stack_size(1 << 20).spawn(work).unwrap().join().unwrap();
}

#[test]
#[cfg_attr(miri, ignore = "takes minutes")]
fn calls_nest_to_a_limit() {
    on_a_small_stack(|| {
        let nested = |depth: usize| {
            run(&format!(
                "function down(n) {{ if (n > 1) {{ return down(n - 1) }} return 0 }}\n\
                 console.log(down({depth}))"
            ))
        };
        assert_eq!(nested(4096), "0\n");
        assert!(nested(4097).starts_with("value error: "), "{}", nested(4097));
    });
}

#[test]
#[cfg_attr(miri, ignore = "takes minutes")]
fn a_program_can_run_after_one_that_went_too_deep() {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    for _ in 0..3 {
        ghost.run("deep.gs", "function f() { return f() }\nf()").unwrap_err();
        ghost.run("fine.gs", "x = [1, 2]\nconsole.log(x)").unwrap();
    }
    assert_eq!(output.0.take(), b"[1, 2]\n[1, 2]\n[1, 2]\n");
}

#[test]
fn a_chain_of_operators_can_be_any_length() {
    let length = if cfg!(miri) { 500 } else { 100_000 };
    on_a_small_stack(move || {
        let sum = run(&format!("x = 1\nconsole.log(x{})", " + x".repeat(length)));
        assert_eq!(sum, format!("{}\n", length + 1));

        let list = "x[0]".to_string() + &".push(1)".repeat(length);
        let report = run(&format!("x = [[]]\n{list}"));
        assert!(report.contains("number has no method `push`"), "{report:.200}");

        let both = run(&format!("x = true\nconsole.log(x{})", " and x".repeat(length)));
        assert_eq!(both, "true\n");
    });
}

#[test]
fn a_file_can_have_a_great_many_statements() {
    let count: u64 = if cfg!(miri) { 200 } else { 100_000 };
    // Different numbers, so that there are as many constants. All of it is
    // inside a loop, so that a jump has to cross it.
    let mut text = "x = 0\nfor (i in 1 .. 2) {\n".to_string();
    for number in 0..count {
        text += &format!("x = x + {number}\n");
    }
    text += "}\nconsole.log(x)";
    assert_eq!(run(&text), format!("{}\n", count * (count - 1)));
}

#[test]
fn a_function_that_is_too_big_is_refused() {
    let count = if cfg!(miri) { return } else { 70_000 };
    let list = format!("x = [{}]\nconsole.log(x.length())", "1, ".repeat(count));
    assert_eq!(run(&list), format!("{count}\n"));

    let arguments = format!("console.log(type({}))", "1, ".repeat(count));
    assert!(run(&arguments).starts_with("value error: "), "{:.200}", run(&arguments));
}

#[test]
fn a_running_program_can_be_stopped() {
    let endless = [
        "while (true) {}",
        "for (i = 0; true; i++) { x = i }",
        "function a(n) { return n }\nwhile (true) { a(1) }",
    ];
    for text in endless {
        let mut ghost = Interpreter::new(io::sink());
        let stopper = ghost.stopper();
        thread::spawn({
            let stopper: Stopper = stopper.clone();
            move || {
                thread::sleep(Duration::from_millis(20));
                stopper.stop();
            }
        });
        let faults = ghost.run("main.gs", text).unwrap_err();
        assert_eq!(faults[0].message, "the program was stopped", "{text}");

        // It stays stopped until told otherwise.
        assert!(ghost.run("main.gs", text).is_err());
        stopper.reset();
        ghost.run("main.gs", "for (i = 0; i < 10; i++) {}").unwrap();
    }
}

#[test]
fn programs_do_not_see_the_names_of_the_one_before() {
    let mut ghost = Interpreter::new(io::sink());
    ghost.run("a.gs", "x = 1").unwrap();
    let faults = ghost.run("b.gs", "console.log(x)").unwrap_err();
    assert_eq!(faults[0].kind, Kind::Name);
}

#[test]
fn checking_a_program_does_not_run_it() {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    ghost.check("main.gs", "console.log(1)\nmissing").unwrap();
    assert_eq!(ghost.check("main.gs", "x = = 1").unwrap_err()[0].kind, Kind::Syntax);
    assert!(output.0.take().is_empty());
}

/// A little of everything the machine does with memory, for Miri to watch.
#[test]
fn values_survive_what_is_done_to_them() {
    let text = r#"
hooks = []
for (i = 0; i < 3; i++) {
	n = i * 10
	hooks.push(function(by = 1, ...rest) { n += by + rest.length(); i += 0; return n })
}
for (at, hook in hooks) { console.log(at, hook(), hook(5, 1, 2), hook(...[1, 2])) }

counts = {a: 1, "b c": [1.5, null]}
counts.a += 4
counts["z"] = {deep: counts["b c"]}
counts.z.deep[1] = "changed"
for (key, value in counts) { console.log(`${key} is ${value}`) }

function up_from(x) { switch (x) { case 0, 1 { return x..3 } default { return null } } }
one = 0; [first, second] = [up_from(1), "b" + "c"]
one = 0; {a: one} = counts
console.log(first, second, one, -one / 2, one % 2 == 1 and !(one > 9))
grown = []
for (i in 1 .. 40) { grown.push(grown.length()) }
console.log(grown[39], grown[-1], grown[40])
"#;
    let expected = "\
0 1 8 10
1 11 18 20
2 21 28 30
a is 5
b c is [1.5, \"changed\"]
z is {deep: [1.5, \"changed\"]}
[1, 2, 3] bc 5 -2.5 true
39 null null
";
    assert_eq!(run(text), expected);
}
