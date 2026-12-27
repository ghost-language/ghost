//! What happens to a program that is changed while it runs.

use ghost_lang::Interpreter;
use ghost_lang::host::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// A program that runs, and the folder its files are in.
struct Program {
    ghost: Interpreter,
    folder: PathBuf,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Program {
    /// Runs the first of some files, which can import the others.
    fn run(files: &[(&str, &str)]) -> Program {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name =
            format!("ghost-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        for (name, text) in files {
            std::fs::write(folder.join(name), text).unwrap();
        }
        let mut ghost = Interpreter::new(std::io::sink());
        ghost.set_directory(&folder);
        ghost.run(files[0].0, files[0].1).unwrap();
        Program { ghost, folder }
    }

    /// Begins a program whose time only passes in `turn`.
    fn begin(text: &str) -> Program {
        let mut program = main_file("");
        program.ghost.begin("main.gs", text).unwrap();
        program
    }

    fn turn(&mut self, milliseconds: u64) {
        self.ghost.turn(Duration::from_millis(milliseconds)).unwrap();
    }

    /// Changes a file, and answers the lines that wait for the next start.
    #[track_caller]
    fn change(&mut self, name: &str, text: &str) -> Vec<usize> {
        std::fs::write(self.folder.join(name), text).unwrap();
        match self.ghost.reload(name, text) {
            Ok(reloaded) => reloaded.expect("the program uses it").later,
            Err(faults) => {
                panic!("{}", self.ghost.render_all(&faults, ghost_lang::color::Profile::Plain))
            }
        }
    }

    /// Changes one that has something wrong with it, and answers what.
    #[track_caller]
    fn fail(&mut self, name: &str, text: &str) -> Vec<String> {
        std::fs::write(self.folder.join(name), text).unwrap();
        let faults = self.ghost.reload(name, text).unwrap_err();
        faults.into_iter().map(|fault| fault.message).collect()
    }

    /// What something in the main file is now.
    #[track_caller]
    fn is(&mut self, what: &str, expected: &str) {
        let found = self.ghost.evaluate("prompt", what).unwrap().unwrap_or("null".into());
        assert_eq!(found, expected, "{what}");
    }

    #[track_caller]
    fn call(&mut self, name: &str) -> Value {
        self.ghost.call(name, &[]).unwrap()
    }
}

fn main_file(text: &str) -> Program {
    Program::run(&[("main.gs", text)])
}

#[test]
fn what_was_changed_begins_again_and_the_rest_goes_on() {
    let mut program = main_file(
        "let score = 0;\nlet speed = 100;\nconst LIVES = 3;\nlet [x, y] = [1, 2];
         function play() { score += speed; }",
    );
    program.call("play");
    program.is("x = 50; score", "100");
    // Only the way it is written is different, and a comment.
    let later = program.change(
        "main.gs",
        "let score   =   0; // points\nlet speed = 5;\nconst LIVES = 9;\nlet [x, y] = [1, 2];
         let more = [];
         function play() { score += speed * 2; more.push(score); }",
    );
    assert!(later.is_empty());
    program.call("play");
    program.is("[score, speed, LIVES, x, y, more]", "[110, 5, 9, 50, 2, [110]]");
}

#[test]
fn a_type_can_say_something_else() {
    let mut program = main_file(
        "type Level = \"easy\" | \"hard\";
         let level: Level = \"easy\";
         function set(to) { level = to; }
         function of(one: Level) { return one; }
         function is_one(one) { return one is Level; }",
    );
    program.is("[is_one(\"none\"), is_one(\"hard\")]", "[false, true]");
    program.is("set(\"hard\"); level", "hard");
    program.change(
        "main.gs",
        "type Level = \"easy\" | \"none\";
         let level: Level = \"easy\";
         function set(to) { level = to; }
         function of(one: Level) { return one; }
         function is_one(one) { return one is Level; }",
    );
    program.is("[is_one(\"none\"), is_one(\"hard\"), of(\"none\")]", "[true, false, \"none\"]");
    program.is("set(\"none\"); level", "none");
    let failed = program.ghost.evaluate("prompt", "set(\"hard\")").unwrap_err();
    assert_eq!(failed[0].message, "`level` has to be a `Level`, got \"hard\"");
    // It can become a class, and be one again.
    let class = "class Level {} function of(one: Level) { return \"fine\"; }";
    program.change("main.gs", class);
    program.is("of(new Level())", "fine");
    program.change("main.gs", "type Level = 1; function of(one: Level) { return one; }");
    program.is("of(1)", "1");
}

#[test]
fn a_variable_can_get_another_type() {
    let mut program = main_file(
        "let score: number = 0; let name = null;
         function set(to) { score = to; name = to; }",
    );
    program.is("set(3); score", "3");
    program.change(
        "main.gs",
        "let score: number | string = 0; let name: string = \"Ada\";
         function set(to) { score = to; name = to; }",
    );
    program.is("set(\"Grace\"); [score, name]", "[\"Grace\", \"Grace\"]");
    let failed = program.ghost.evaluate("prompt", "set(5)").unwrap_err();
    assert_eq!(failed[0].message, "`name` has to be a string, got a number");
    program.change("main.gs", "let score = 0; let name = \"\"; function set(to) { name = to; }");
    program.is("set([]); name", "[]");
}

#[test]
fn a_constant_follows_the_ones_it_is_made_of() {
    let mut program = main_file(
        "const TILE = 16; const ACROSS = 20; const WIDTH = TILE * ACROSS; const ROOM = [WIDTH, 5];
         let zoom = TILE; let made = 0; function make() { made++; return TILE; } const OWN = make();",
    );
    program.change(
        "main.gs",
        "const TILE = 32; const ACROSS = 20; const WIDTH = TILE * ACROSS; const ROOM = [WIDTH, 5];
         let zoom = TILE; let made = 0; function make() { made++; return TILE; } const OWN = make();",
    );
    // A variable is the program's to change, and a call could do anything.
    program.is("[WIDTH, ROOM, zoom, OWN, made]", "[640, [640, 5], 16, 16, 1]");
}

const PLAYER: &str = "
class Thing { name = \"thing\"; describe() { return `a ${this.name}`; } }
class Player extends Thing {
    static made = 0;
    static all = [];
    speed = 100;
    #x = 0;
    constructor() { super(); this.health = 3; Player.made++; Player.all.push(this); }
    move() { this.#x += this.speed; return this.#x; }
    later() { return () => this.#x; }
}
let player = new Player();
let move = player.move;
let later = player.later();
function step(thing) { return thing.move(); }
function look() { return player.describe(); }";

fn private(text: &str) -> String {
    text.replace("#x = 0", "private x = 0").replace("#x", "x")
}

#[test]
fn an_instance_has_the_new_methods_and_keeps_its_fields() {
    let before = private(PLAYER);
    let mut program = main_file(&before);
    program.is("step(player)", "100");
    program.is("look()", "a thing");
    let after = before
        .replace("this.x += this.speed; return this.x;", "this.x -= 1; return this.x;")
        .replace("return `a ${", "return `one ${")
        .replace("\nclass Thing", "\n// a line more\n\nclass Thing");
    program.change("main.gs", &after);
    program.is("step(player)", "99");
    program.is("look()", "one thing");
    // One that was taken from it before does the same, and code from then may still use
    // what is private.
    program.is("move()", "98");
    program.is("later()", "98");
    program.is("player is Player and player is Thing", "true");
    program.is("[Player.made, Player.all.length(), Player.all[0] == player]", "[1, 1, true]");
    program.is("new Player().name", "thing");
}

#[test]
fn a_field_that_is_new_or_different_is_given_to_instances() {
    let before = private(PLAYER);
    let mut program = main_file(&before);
    program.is("step(player)", "100");
    let after = before
        .replace("speed = 100;", "trail = [this.name]; dash = 2; speed = 7;")
        .replace("name = \"thing\";", "age = 40; name = \"thing\"; ")
        .replace(
            "this.x += this.speed;",
            "this.x += this.speed * this.dash; this.trail.push(this.x);",
        );
    program.change("main.gs", &after);
    program.is("step(player)", "114");
    program.is("[player.trail, player.age, player.health]", "[[\"thing\", 114], 40, 3]");
    // One that is gone, and one that is somewhere else.
    let after = after.replace("dash = 2;", "").replace(" * this.dash", "").replace("age = 40;", "");
    program.change("main.gs", &after);
    program.is("step(player)", "121");
    program
        .is("[player.trail, player.health, player.name]", "[[\"thing\", 114, 121], 3, \"thing\"]");
}

#[test]
fn static_fields_keep_what_they_have_unless_they_were_changed() {
    let text = |list: &str, more: &str| {
        format!(
            "let runs = 0; function count() {{ runs++; return runs; }}
             class Game {{ static scenes = {list}; static id = count(); {more} }}
             class Child extends Game {{ static own = 1; }}"
        )
    };
    let mut program = main_file(&text("[1]", ""));
    program.is("Game.scenes.push(2); Child.own = 5; Child.scenes", "[1, 2]");
    program.change("main.gs", &text("[1]", "say() { return 1; }"));
    program
        .is("[Game.scenes, Child.scenes, Child.own, Game.id, runs]", "[[1, 2], [1, 2], 5, 1, 1]");
    program.change("main.gs", &text("[9]", "static more = new Game().say(); say() { return 2; }"));
    program.is("[Game.scenes, Child.scenes, Game.id, Game.more]", "[[9], [9], 1, 2]");
}

#[test]
fn a_case_of_an_enum_stays_the_same_one() {
    let mut program = main_file(
        "enum State { Idle, Walking = 5 } let state = State.Walking;
         function name() { return state == State.Walking ? \"walks\" : \"no\"; }",
    );
    program.change(
        "main.gs",
        "enum State { Jumping, Walking = 6, Idle; isMoving() { return this != State.Idle; } }
         let state = State.Walking;
         function name() { return state == State.Walking ? \"still walks\" : \"no\"; }",
    );
    program.is("name()", "still walks");
    program.is("[state.value, state.isMoving(), State.from(6) == state]", "[6, true, true]");
    program.is("State.cases().map((it) => it.name)", "[\"Jumping\", \"Walking\", \"Idle\"]");
}

#[test]
fn a_trait_and_an_interface_are_what_they_were_to_everything_built_on_them() {
    let text = |sound: &str| {
        format!(
            "interface Loud {{ shout(); }}
             trait Voice {{ volume = 1; shout() {{ this.volume++; return \"{sound}\" + this.word(); }} }}
             class Dog implements Loud {{ use Voice; word() {{ return \"woof\"; }} }}
             let dog = new Dog(); let shout = dog.shout;"
        )
    };
    let mut program = main_file(&text("a "));
    program.is("dog.shout()", "a woof");
    program.change("main.gs", &text("one "));
    program.is("[dog.shout(), shout(), dog.volume]", "[\"one woof\", \"one woof\", 4]");
    program.is("[dog is Loud, dog is Voice]", "[true, true]");
}

#[test]
fn whoever_has_a_function_has_the_new_one() {
    let mut program = main_file(
        "function jump() { return 1; } const land = () => 10; let swap = () => 100;
         let buttons = { \"a\": jump, \"b\": land }; let other = swap; swap = jump;",
    );
    program.change(
        "main.gs",
        "function jump() { return 2; } const land = () => 20; let swap = () => 100;
         let buttons = { \"a\": jump, \"b\": land }; let other = swap; swap = jump;",
    );
    program.is("[buttons.a(), buttons.b(), other(), swap()]", "[2, 20, 100, 2]");
}

#[test]
fn a_change_reaches_the_files_that_import_it() {
    let main =
        "import { SPEED, step } from \"data\"; import \"player\" as people; import * from \"more\";
         const FAST = SPEED * 2; let player = new people.Player();
         function update() { return [player.move(), step(1), FAST, extra()]; }";
    let data = "export const SPEED = 10; export function step(by) { return by; }";
    let player = "import { SPEED, step } from \"data\";
         export class Base { x = 0; } export class Player extends Base {
         move() { this.x += step(SPEED); return this.x; } }";
    let more = "export function extra() { return \"more\"; }";
    let files = [("main.gs", main), ("data.gs", data), ("player.gs", player), ("more.gs", more)];
    let mut program = Program::run(
        &files
            .map(|(name, text)| (name, text.to_owned()))
            .each_ref()
            .map(|(name, text)| (*name, text.as_str())),
    );
    program.is("update()", "[10, 1, 20, \"more\"]");
    program.change("data.gs", "export const SPEED = 3; export function step(by) { return -by; }");
    program.is("update()", "[7, -1, 6, \"more\"]");
    program.change("more.gs", "export function extra() { return \"even more\"; }");
    program.is("update()", "[4, -1, 6, \"even more\"]");
    program.change("player.gs", &player.replace("x = 0;", "x = 0; size = 1;").replace("+=", "*="));
    program.is("[update(), player.size]", "[[-12, -1, 6, \"even more\"], 1]");
    assert_eq!(program.ghost.reload("other.gs", "let x = 1;"), Ok(None));
}

#[test]
fn a_file_can_import_another_that_nothing_did_before() {
    let mut program = main_file("let score = 4; function update() { return score; }");
    std::fs::write(program.folder.join("bonus.gs"), "export let bonus = 7;").unwrap();
    program.change(
        "main.gs",
        "import { bonus } from \"bonus\"; let score = 4; function update() { return score + bonus; }",
    );
    program.is("update()", "11");
    program.change("bonus.gs", "export let bonus = 8;");
    program.is("update()", "12");
}

#[test]
fn what_only_makes_sense_at_the_start_waits_for_it() {
    let mut program = main_file(
        "let list = []; for (let i in 0..2) { list.push(i); }
         let map = {}; map.size = 1; list.push(9);",
    );
    let later = program.change(
        "main.gs",
        "let list = []; for (let i in 0..3) { list.push(i); }
         let map = {}; map.size = 2; map.name = \"new\";\nlist.push(9);\nlist.push(10);",
    );
    assert_eq!(later, [1, 4]);
    program.is("[list, map]", "[[0, 1, 2, 9], {size: 2, name: \"new\"}]");
}

#[test]
fn a_file_with_a_mistake_changes_nothing() {
    let mut program = main_file("let x = 1; function f() { return x; }");
    assert_eq!(program.fail("main.gs", "let x = 2; function f() { return x + ; }").len(), 1);
    let twice = program.fail("main.gs", "let x = 2; let x = 3; function f() { return 5; }");
    assert_eq!(twice, ["`x` is already declared in this block"]);
    program.is("f()", "1");
}

#[test]
fn a_statement_that_fails_stops_only_itself_and_is_tried_again() {
    let mut program = main_file("function make() { return 1; } let x = 5;");
    let after = "function make() { throw new Error(\"not yet\"); } let made = make(); let x = 6;";
    assert_eq!(program.fail("main.gs", after), ["not yet"]);
    program.is("x", "6");
    program.change("main.gs", &after.replace("throw new Error(\"not yet\")", "return 3"));
    program.is("[made, x]", "[3, 6]");
}

#[test]
fn what_is_gone_is_not_there_any_more() {
    let mut program =
        main_file("let x = 1; function draw() {} function get() { return x; } let old = () => x;");
    program.change("main.gs", "function get() { return x; } let old = () => x;");
    assert!(!program.ghost.declares("draw"));
    let fault = program.ghost.call("get", &[]).unwrap_err();
    assert_eq!(fault.message, "there is no variable called `x`");
    program.is("old()", "1");
}

#[test]
fn a_name_can_become_something_else() {
    let mut program = main_file("class A { x = 1; } let a = new A(); function b() { return 1; }");
    program
        .change("main.gs", "trait A { x = 1; } let a = 3; class b { static get() { return 2; } }");
    program.is("[a, b.get()]", "[3, 2]");
    program.change("main.gs", "enum A { One } let a = A.One; const b = 4;");
    program.is("[a.name, b]", "[\"One\", 4]");
}

#[test]
fn it_can_be_changed_again_and_again() {
    let text = |turn: usize| {
        let more: String = (0..turn % 5).map(|field| format!("field{field} = [{turn}];")).collect();
        format!(
            "class Ball {{ {more} size = 1; grow() {{ this.size += {turn}; return this.size; }} }}
             let balls = []; let sum = 0;
             function make() {{ balls.push(new Ball()); }}
             function update() {{ sum = 0; for (let ball in balls) {{ ball.grow(); sum += ball.size; }} }}"
        )
    };
    let mut program = main_file(&text(0));
    let turns = if cfg!(miri) { 8 } else { 60 };
    let mut sizes: Vec<usize> = Vec::new();
    for turn in 1..turns {
        program.call("make");
        sizes.push(1);
        program.change("main.gs", &text(turn));
        program.call("update");
        sizes.iter_mut().for_each(|size| *size += turn);
        program.is("sum", &sizes.iter().sum::<usize>().to_string());
    }
}

#[test]
fn a_report_quotes_the_file_as_it_is_now() {
    let mut program = main_file("function fail() { return 1 + null; }");
    program.change("main.gs", "// one\n// two\n\nfunction fail() { return 1 + null; }");
    let fault = program.ghost.call("fail", &[]).unwrap_err();
    let report = program.ghost.render(&fault, ghost_lang::color::Profile::Plain);
    assert!(report.contains("main.gs:4:28"), "{report}");
}

#[test]
fn a_call_that_only_sets_something_up_is_made_again() {
    use ghost_lang::host::{Kept, Module};
    use std::{cell::RefCell, rc::Rc};

    let shown: Rc<RefCell<Vec<Kept>>> = Rc::default();
    let kept = shown.clone();
    let editor = Module::new("editor").repeated("panel").function("panel", 1, move |call| {
        kept.borrow_mut().push(call.function(0)?);
        Ok(Value::Null)
    });
    let mut ghost = Interpreter::new(std::io::sink());
    ghost.add_module("lumen", editor);
    let text = |more: &str| {
        format!(
            "import \"lumen:editor\"; import {{ panel }} from \"lumen:editor\"; let x = 1; {more}
             editor.panel(() => x); panel(() => x + 1); if (x == 1) {{ x = 5; }}"
        )
    };
    ghost.run("main.gs", &text("")).unwrap();
    assert_eq!(shown.borrow().len(), 2);
    ghost.reload("main.gs", &text("let y = 1;")).unwrap();
    let last = shown.borrow().last().unwrap().clone();
    assert_eq!((shown.borrow().len(), ghost.call_kept(&last, &[]).unwrap()), (4, 6.into()));
}

#[test]
fn a_call_that_waits_ends_as_it_began() {
    // `evaluate` lets real time pass, which must not be enough.
    const LONG: u64 = 1_000_000;
    let text = |add: &str, field: &str| {
        format!(
            "import {{ wait }} from \"ghost:timer\";
             class Player {{ {field} points = 1; worth() {{ return this.points * {add}; }} }}
             const player = new Player();
             let log = [];
             async function play(name) {{
                 for (let i in 1..3) {{
                     log.push(`${{name}} ${{i}} ${{player.points}} ${{player.worth()}} {add}`);
                     await wait({LONG});
                 }}
                 log.push(`${{name}} over {add}`);
             }}
             async function first() {{ await play(\"a\"); return {add}; }}
             let answer = null;"
        )
    };
    let mut program = Program::begin(&text("1", ""));
    program.ghost.evaluate("prompt", "first().toString(); null").unwrap();
    program.turn(0);
    program.is("log", "[\"a 1 1 1 1\"]");
    // The code is longer now, and the fields of the instance are somewhere else.
    let longer = text("10", "name = \"Fido\"; age = 3;")
        .replace("for (let i in", "const [p, q] = [name, name]; log.push(p + q); for (let i in");
    program.change("main.gs", &longer);
    program.ghost.evaluate("prompt", "log = []; play(\"b\");").unwrap();
    program.turn(LONG);
    program.is("log", "[\"bb\", \"b 1 1 10 10\", \"a 2 1 10 1\", \"b 2 1 10 10\"]");
    // It can be changed again while both of them wait.
    program.change("main.gs", &text("5", ""));
    program.ghost.evaluate("prompt", "log = [];").unwrap();
    program.turn(LONG);
    program.turn(LONG);
    let ends = "[\"a 3 1 5 1\", \"b 3 1 5 10\", \"a over 1\", \"b over 10\"]";
    program.is("log", ends);
}

#[test]
fn a_generator_ends_as_it_began() {
    let mut program = main_file(
        "function count() { yield 1; yield 2; yield 3; }
         let numbers = count();",
    );
    program.is("numbers.next()", "1");
    program.change("main.gs", "function count() { yield 10; }\nlet numbers = count();");
    program.is("numbers.next()", "2");
    program.is("[...count()]", "[10]");
    program.is("numbers.next()", "3");
}

#[test]
fn a_function_can_begin_to_wait_and_a_variable_waits_for_what_it_is_given() {
    let mut program = main_file(
        "import { wait } from \"ghost:timer\";
         function load() { return 1; }
         let level = load();
         const twice = [level, level];",
    );
    program.change(
        "main.gs",
        "import { wait } from \"ghost:timer\";
         async function load() { await wait(5); return 2; }
         let level = await load();
         const twice = [level, level];",
    );
    program.is("level", "2");
    program.is("twice", "[2, 2]");
    let failed = program.fail(
        "main.gs",
        "import { wait } from \"ghost:timer\";
         async function load() { await wait(5); return 2; }
         let level = await new Promise();
         const twice = [level, level];",
    );
    assert_eq!(failed, ["this promise is never going to be settled"]);
    program.is("level", "2");
    program.change("main.gs", "let level = 3;\nconst twice = [level, level];");
    program.is("twice", "[3, 3]");
}

#[test]
fn a_program_that_waits_outside_of_its_functions_is_left_alone() {
    let text = "import { wait } from \"ghost:timer\";
         let x = 1;
         await wait(10);
         let y = x;";
    let mut program = Program::begin(text);
    let changed = text.replace("x = 1", "x = 2");
    let failed = program.fail("main.gs", &changed);
    assert_eq!(failed, ["a program can't be changed while it waits outside of its functions"]);
    program.turn(10);
    program.is("[x, y]", "[1, 1]");
    program.change("main.gs", &changed);
    program.is("[x, y]", "[2, 1]");
}

#[test]
fn an_app_goes_on_with_its_new_methods() {
    let text = |look: &str| {
        format!(
            "import {{ App, simulate }} from \"ghost:terminal\";
             class Counter extends App {{
                 private count = 0;
                 key(key) {{ this.count++; }}
                 view() {{ return `{look} ${{this.count}}`; }}
             }}
             const screen = simulate(new Counter());
             async function press() {{ await screen.press(\"a\"); }}"
        )
    };
    let mut program = main_file(&text("so far"));
    program.call("press");
    program.is("screen.text", "so far 1");
    program.change("main.gs", &text("now"));
    program.call("press");
    program.is("screen.text", "now 2");
}

#[test]
fn a_tag_calls_what_its_function_is_now() {
    let program = |takes: &str, gives: &str| {
        format!(
            "function Card({{ {takes} }}) {{ return {gives}; }}\nfunction show() {{ return (<Card title=\"a\" {{...{{ stars: 2 }}}}>b</Card>); }}\n"
        )
    };
    let mut running = main_file(&program("title, children", "title"));
    running.is("show()", "a");
    running.is("show()", "a");
    assert!(running.change("main.gs", &program("title, stars, children", "stars")).is_empty());
    running.is("show()", "2");
    assert!(
        running.change("main.gs", &program("title, ...rest", "rest.keys().length()")).is_empty()
    );
    running.is("show()", "2");
    running.change("main.gs", &program("stars, children", "stars"));
    let fault = running.ghost.evaluate("prompt", "show()").unwrap_err();
    assert_eq!(fault[0].message, "`<Card>` has no attribute `title`");
}
