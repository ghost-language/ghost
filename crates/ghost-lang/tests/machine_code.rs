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

    /// What something comes to, or what is wrong with it.
    fn answer(&mut self, what: &str) -> String {
        match self.0.evaluate("prompt", &what.replace("OFTEN", OFTEN)) {
            Ok(found) => found.unwrap_or("null".into()),
            Err(faults) => faults.iter().map(|fault| fault.message.clone()).collect(),
        }
    }

    #[track_caller]
    fn is(&mut self, what: &str, expected: &str) {
        assert_eq!(self.answer(what), expected, "{what}");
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

#[test]
fn methods_of_numbers_answer_as_ever() {
    // Each is trained with other numbers, so that each is made in another way.
    let trained = [
        ("whole", "i % 7 - 3", "i % 3 - 4", "i % 3 + 1"),
        ("split", "i % 7 * 0.5 - 1", "-1.5", "1.5"),
        ("mixed", "i % 2 == 0 ? i : i * 0.25", "0", "100"),
        ("either", "i * 0.001", "0", "1"),
        (
            "changing",
            "i % 2 == 0 ? i : i * 0.25",
            "i % 3 == 0 ? 0 : 0.5",
            "i % 5 == 0 ? 100 : 99.5",
        ),
    ];
    let methods = ["floor()", "ceil()", "round()", "abs()", "round(1)", "isEven()", "pow(2)"];
    let mut text =
        String::from("import \"ghost:math\";\nlet nan = math.infinity - math.infinity;\n");
    for (name, number, low, high) in trained {
        for (place, method) in methods.iter().enumerate() {
            text += &format!("function {name}{place}(it) {{ return it.{method}; }}\n");
            text += &format!("for (let i in 0..OFTEN) {{ {name}{place}({number}); }}\n");
        }
        text += &format!("function {name}Clamp(it, low, high) {{ return it.clamp(low, high); }}\n");
        text += &format!("for (let i in 0..OFTEN) {{ {name}Clamp({number}, {low}, {high}); }}\n");
    }
    let mut program = Program::run(&text);
    let numbers = [
        "0",
        "3",
        "-3",
        "0.5",
        "-0.5",
        "1.5",
        "2.5",
        "-2.5",
        "-0.0",
        "0.49999999999999994",
        "7.999",
        "4503599627370497.5",
        "9007199254740993",
        "9100000000000000.0",
        "1e300",
        "math.infinity",
        "-math.infinity",
        "nan",
        "9223372036854775807",
        "(-9223372036854775807 - 1)",
        "null",
        "\"a\"",
    ];
    let exactly = |call: &str| format!("[{call}]");
    for (name, ..) in trained {
        for number in numbers {
            for (place, method) in methods.iter().enumerate() {
                let expected = program.answer(&exactly(&format!("({number}).{method}")));
                let found = program.answer(&exactly(&format!("{name}{place}({number})")));
                assert_same(&found, &expected, &format!("{name}: ({number}).{method}"));
            }
            for [low, high] in [
                ["-1", "1"],
                ["-1.5", "1"],
                ["0", "2.5"],
                ["0.5", "0.5"],
                ["1", "-1"],
                ["nan", "1"],
                ["0", "nan"],
                ["9007199254740992", "9007199254740992"],
                ["0", "null"],
            ] {
                let expected =
                    program.answer(&exactly(&format!("({number}).clamp({low}, {high})")));
                let call = format!("{name}Clamp({number}, {low}, {high})");
                let found = program.answer(&exactly(&call));
                assert_same(&found, &expected, &call);
            }
        }
    }
}

/// Reports name what they are about, which is not the same in a function.
#[track_caller]
fn assert_same(found: &str, expected: &str, what: &str) {
    let is_fault = |text: &str| !text.starts_with('[');
    if is_fault(found) && is_fault(expected) {
        return;
    }
    assert_eq!(found, expected, "{what}");
}

#[test]
fn whole_numbers_stay_whole_and_decimals_decimals() {
    let mut program = Program::run(
        "function low(it) { return it.clamp(0, 1.0); }
         function near(it) { return it.round() + 9007199254740992; }
         function size(it) { return it.abs() + 9007199254740992; }
         for (let i in 0..OFTEN) { low(i % 4 - 1.5); near(i * 0.5); size(i % 2 == 0 ? i : i * 0.5); }",
    );
    // A decimal can't tell these two from the one below them.
    program.is("near(0.6)", "9007199254740993");
    program.is("size(-1)", "9007199254740993");
    program.is("low(-1) + 9007199254740993", "9007199254740993");
    program.is(
        "size(-9223372036854775807 - 1)",
        "the result of `number.abs()` is outside the range of whole numbers",
    );
    program.is("low(null)", "`it` is null, so it has no `clamp()`");
}

#[test]
fn getters_are_read_as_ever() {
    let text = |share: &str| {
        format!(
            "class Thing {{
                 health = 4;
                 get share() {{ return {share}; }}
                 get isBuilding() {{ return false; }}
                 get deep() {{ return this.isBuilding ? 1 : this.share + 1; }}
             }}
             class Unit extends Thing {{ get isBuilding() {{ return this.health > 100; }} }}
             class Wall {{ share = 9; isBuilding = true; deep = 7; }}
             class Tower {{ share = 20; get isBuilding() {{ return this.share == 20; }} }}
             class Broken {{ get share() {{ throw new Error(\"no share\"); }} }}
             class Endless {{ get share() {{ return this.share; }} }}
             class Closed {{ private get share() {{ return 1; }} }}
             function share(it) {{ return it.share; }}
             function deep(it) {{ return it.deep; }}
             function safely(it) {{ try {{ return it.share; }} catch (error) {{ return error.message; }} }}
             function last(all, place) {{ return all[place].share; }}
             function sum(all) {{
                 let sum = 0;
                 for (let it in all) {{ sum += it.share + (it.isBuilding ? 100 : 0); }}
                 return sum;
             }}
             let thing = new Thing();
             let all = [thing, new Unit(), new Wall()];
             function often() {{
                 for (let i = 0; i < OFTEN; i++) {{ share(thing); deep(thing); safely(thing); sum(all); last(all, i % 3); }}
             }}
             often();
             often();"
        )
    };
    let mut program = Program::run(&text("this.health * 2"));
    program.is("[share(thing), deep(thing), safely(thing), sum(all)]", "[8, 9, 8, 125]");
    program.is("share(new Unit())", "8");
    program.is("share(new Wall())", "9");
    program.is("deep(new Wall())", "7");
    program.is("share({ share: 3 })", "3");
    program.is("share(new Broken())", "no share");
    program.is("safely(new Broken())", "no share");
    program.is(
        "sum([thing, new Wall(), new Unit(), new Unit(), { share: 1, isBuilding: false }])",
        "134",
    );
    program.is("sum([new Wall(), new Tower(), thing])", "237");
    program.is("last([new Wall(), new Tower()], 1)", "20");
    program.is("last([thing, new Broken()], 1)", "no share");
    program.is("share(new Closed())", "`share` is private to `Closed`");
    program.is("share(null)", "`it` is null, so it has no `share`");
    program.is("share(new Endless()) == null", "`Endless.share` never stops calling itself");
    program.changes_to(&text("`${this.health}`.length() + 0.5"));
    program.is("often()", "null");
    program.is("[share(thing), deep(thing), safely(thing), sum(all)]", "[1.5, 2.5, 1.5, 112]");
    program.is("thing.health = 200; sum(all)", "114");
}

#[test]
fn a_getter_that_begins_to_fail_is_told_of_where_it_was_read() {
    let mut program = Program::run(
        "class Box {
             size = 1;
             get half() { return this.size / 2; }
         }
         function halves(box, times) {
             let all = 0;
             for (let i = 0; i < times; i++) { if (i == 15000) { box.size = null; } all += box.half; }
             return all;
         }
         function tries() {
             let box = new Box();
             try { return halves(box, OFTEN); } catch (error) { return `${error.message}, ${box.size}`; }
         }",
    );
    program.is("halves(new Box(), 14000)", "7000");
    program.is("tries()", "can't divide null by a number, null");
    program.is("tries()", "can't divide null by a number, null");
}

#[test]
fn remainders_of_any_two_numbers_are_as_ever() {
    // Each is trained with other numbers, so that each is made in another way.
    let trained = [
        ("whole", "i", "64"),
        ("split", "i * 0.5", "2.5"),
        ("left", "i % 2 == 0 ? i : i * 0.25", "64"),
        ("right", "i", "i % 2 == 0 ? 7 : 2.5"),
        ("both", "i % 2 == 0 ? i : i * 0.25", "i % 3 == 0 ? 7 : 2.5"),
    ];
    let mut text =
        String::from("import \"ghost:math\";\nlet nan = math.infinity - math.infinity;\n");
    for (name, left, right) in trained {
        text += &format!("function {name}(a, b) {{ return a % b; }}\n");
        text += &format!("function {name}By(a) {{ return a % 8; }}\n");
        text +=
            &format!("for (let i in 0..OFTEN) {{ {name}({left}, {right}); {name}By({left}); }}\n");
    }
    let mut program = Program::run(&text);
    let lowest = "(-9223372036854775807 - 1)";
    let numbers = [
        "0",
        "7",
        "-7",
        "0.0",
        "-0.0",
        "5.5",
        "-5.5",
        "1",
        "-1",
        "9007199254740993",
        lowest,
        "1e300",
        "math.infinity",
        "nan",
        "null",
        "\"a\"",
        "[1, 2]",
    ];
    for (name, ..) in trained {
        for a in numbers {
            let expected = program.answer(&format!("[({a}) % 8]"));
            let call = format!("{name}By({a})");
            let found = program.answer(&format!("[{call}]"));
            assert_same(&found, &expected, &call);
            for b in numbers {
                let expected = program.answer(&format!("[({a}) % ({b})]"));
                let call = format!("{name}({a}, {b})");
                let found = program.answer(&format!("[{call}]"));
                assert_same(&found, &expected, &call);
            }
        }
    }
    program.is("both(5, 0)", "can't take the remainder of a division by zero");
}
