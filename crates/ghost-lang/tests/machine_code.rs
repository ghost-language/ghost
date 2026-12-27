//! What runs often becomes machine code, which nobody may notice. The programs here go on for long
//! enough that it does, and then something changes that the code has counted on.

use ghost_lang::Interpreter;
use ghost_lang::color::Profile;

/// Work that is done until its function has machine code, on any computer.
const OFTEN: &str = "20000";

struct Program(Interpreter);

impl Program {
    fn run(text: &str) -> Program {
        let mut ghost = Interpreter::new(std::io::sink());
        let text = text.replace("OFTEN", OFTEN);
        if let Err(faults) = ghost.run("main.gs", &text) {
            panic!("{}", ghost.render_all(&faults, Profile::Plain));
        }
        Program(ghost)
    }

    #[track_caller]
    fn is(&mut self, what: &str, expected: &str) {
        let found = match self.0.evaluate("prompt", &what.replace("OFTEN", OFTEN)) {
            Ok(found) => found.unwrap_or("null".into()),
            Err(faults) => faults.iter().map(|fault| fault.message.clone()).collect(),
        };
        assert_eq!(found, expected, "{what}");
    }

    #[track_caller]
    fn changes_to(&mut self, text: &str) {
        self.0.reload("main.gs", &text.replace("OFTEN", OFTEN)).unwrap().unwrap();
    }
}

#[test]
fn a_constant_can_get_another_value_when_a_file_changes() {
    let text = |speed: &str| {
        format!(
            "const SPEED = {speed};
             function far(times) {{
                 let all = 0;
                 for (let i = 0; i < times; i++) {{ all += SPEED; }}
                 return all;
             }}
             function often() {{ let last = 0; for (let i = 0; i < OFTEN; i++) {{ last = far(2); }} return last; }}
             let first = often();"
        )
    };
    let mut program = Program::run(&text("3"));
    program.is("often()", "6");
    program.changes_to(&text("0.5"));
    program.is("often()", "1");
    program.changes_to(&text("\"a\""));
    program.is("far(1)", "can't add a number and a string");
}

#[test]
fn functions_and_methods_can_be_others_when_a_file_changes() {
    let text = |sum: &str, area: &str| {
        format!(
            "class Box {{ size = 2; area() {{ return {area}; }} }}
             function sum(a, b) {{ return {sum}; }}
             function often(box) {{
                 let last = 0;
                 for (let i = 0; i < OFTEN; i++) {{ last = sum(box.area(), 1); }}
                 return last;
             }}
             let box = new Box();"
        )
    };
    let mut program = Program::run(&text("a + b", "this.size * this.size"));
    program.is("often(box)", "5");
    program.changes_to(&text("a - b", "this.size * this.size"));
    program.is("often(box)", "3");
    program.changes_to(&text("a - b", "`${this.size}`.length() + 9"));
    program.is("often(box)", "9");
}

#[test]
fn what_was_never_seen_before_is_as_right_as_what_was() {
    let mut program = Program::run(
        "class Cat { name = \"cat\"; legs() { return 4; } }
         class Bird { wings = 2; name = \"bird\"; legs() { return 2; } }
         function plus(a, b) { return a + b; }
         function legs(of) { return of.legs(); }
         function name(of) { return of.name; }
         function at(list, place) { return list[place]; }
         let numbers = [1, 2, 3];
         let cat = new Cat();
         let bird = new Bird();
         function often() {
             for (let i = 0; i < OFTEN; i++) { plus(i, 1); legs(cat); name(cat); at(numbers, i % 3); }
         }
         often();
         often();",
    );
    program.is("plus(1, 2)", "3");
    program.is("plus(1.5, 2)", "3.5");
    program.is("plus(\"a\", \"b\")", "ab");
    program.is("plus([1, 2], 3)", "[4, 5]");
    program.is(
        "plus(9223372036854775807, 1)",
        "the result of `+` is outside the range of whole numbers",
    );
    program.is("plus(1, null)", "can't add a number and null");
    program.is("legs(bird) + legs(cat)", "6");
    program.is("name(bird)", "bird");
    program.is("name({ \"name\": \"map\" })", "map");
    program.is("at(numbers, 7)", "null");
    program.is("at(numbers, -1)", "null");
    program.is("at({ \"a\": 5 }, \"a\")", "5");
    program.is("legs(null)", "`of` is null, so it has no `legs()`");
}

#[test]
fn whole_numbers_and_decimals_are_compared_as_ever() {
    let mut program = Program::run(
        "function orders(a, b) {
             return [a < b, a <= b, a > b, a >= b, a == b, a != b].map(it => it ? 1 : 0).join(\"\");
         }
         let both = [1, 1.5, 2, 2.0, -0.0, 0];
         for (let i = 0; i < OFTEN; i++) { orders(both[i % 6], both[i % 5]); }",
    );
    let nan = "(math.infinity - math.infinity)";
    program.is("import \"ghost:math\";", "null");
    for (a, b, expected) in [
        ("1", "1.5", "110001"),
        ("2.0", "2", "010110"),
        ("-0.0", "0", "010110"),
        // As decimals these two would be the same.
        ("9007199254740993", "9007199254740992", "001101"),
        ("-3", "2", "110001"),
        ("0.5", "0.25", "001101"),
        (nan, "1", "000001"),
        (nan, nan, "000001"),
    ] {
        program.is(&format!("orders({a}, {b})"), expected);
    }
}

#[test]
fn calls_that_never_end_are_stopped() {
    let mut program = Program::run(
        "function down(n) { if (n == 0) { return 0; } return down(n - 1) + 1; }
         function deep(n) { return deep(n + 1) + 1; }
         for (let i = 0; i < 2000; i++) { down(20); }",
    );
    program.is("down(900)", "900");
    let mut plain = Program::run("function deep(n) { return deep(n + 1) + 1; }");
    let message = match plain.0.evaluate("prompt", "deep(0)") {
        Err(faults) => faults[0].message.clone(),
        Ok(_) => panic!("it can't have ended"),
    };
    program.is("deep(0)", &message);
    program.is("down(900)", "900");
}

#[test]
fn a_fault_says_where_it_was_and_can_be_caught() {
    let mut program = Program::run(
        "function half(n) {
             if (n > 19990) { throw new Error(`no half of ${n}`); }
             return n / 2;
         }
         let caught = 0;
         function often() {
             for (let i = 0; i < OFTEN; i++) {
                 try { half(i); } catch (error) { caught += 1; }
             }
         }
         often();",
    );
    program.is("caught", "9");
    let faults = program.0.evaluate("prompt", "half(20000)").unwrap_err();
    let report = program.0.render_all(&faults, Profile::Plain);
    assert!(report.contains("no half of 20000") && report.contains("main.gs:2"), "{report}");
}

#[test]
fn many_interpreters_can_come_and_go() {
    for round in 0..24 {
        let mut program = Program::run(
            "function sum(n) { let all = 0; for (let i = 0; i < n; i++) { all += i; } return all; }
             for (let i = 0; i < 200; i++) { sum(100); }",
        );
        program.is(&format!("sum({round} + 100)"), &((99 + round) * (100 + round) / 2).to_string());
    }
}

#[test]
fn a_variable_with_a_type_is_held_to_it() {
    let mut program = Program::run(
        "type Small = 0 | 1 | 2;
         let last: Small | string = 0;
         function often(values) {
             let count: number = 0;
             let sum: number | string = 0;
             for (let i: number = 0; i < OFTEN; i++) {
                 const value: Small = values[i % values.length()];
                 count += value; sum = value; last = value;
             }
             return [count > 0, sum, last];
         }
         function add(times, step) {
             let count: number = 0;
             for (let i = 0; i < times; i++) { count = step(count); }
             return count;
         }",
    );
    program.is("often([1, 2])", "[true, 2, 2]");
    program.is("often([1, 2.0])", "[true, 2, 2]");
    program.is("often([1, 3])", "`value` has to be a `Small`, got 3");
    program.is("last", "1");
    program.is("add(OFTEN, n => n + 1)", OFTEN);
    program.is(
        "add(OFTEN, n => n + 1 < OFTEN ? n + 1 : null)",
        "`count` has to be a number, got null",
    );
}
