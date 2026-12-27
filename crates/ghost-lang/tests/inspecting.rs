//! Looking at a program's variables from outside, and changing them.

use ghost_lang::Interpreter;
use ghost_lang::host::Value;

const PROGRAM: &str = r#"
import { round } from "ghost:math";
trait Loud { volume = 7; }
class Thing { name = "thing"; }
class Player extends Thing {
    use Loud;
    static made = 0;
    static readonly MOST = 4;
    speed: number = -1.5;
    private bag = [];
    readonly id = 12;
    constructor() { super(); this.health = 3; Player.made++; }
    move() { return this.speed; }
}
enum State { Idle, Walking }
const SIZE = 16;
let player = new Player();
let state = State.Walking;
let map = { size: 4, "two words": [1, { deep: true }], 5: null, sum: 1 + 1 };
let [a, b] = [1, 2];
let nothing = null;
let step = () => 1;
let text = "one\ntwo";
let door = new Promise();
let itself = []; itself.push(itself);
function get() { return [SIZE, player.move(), map, a, Player.made]; }
"#;

fn ghost() -> Interpreter {
    let mut ghost = Interpreter::new(std::io::sink());
    ghost.run("main.gs", PROGRAM).unwrap();
    ghost
}

/// The parts of something, with a `+` after what has parts and a `!` after what can't be
/// changed.
fn shown(ghost: &mut Interpreter, path: &[&str]) -> Vec<String> {
    let mark = |is: bool, with: &'static str| if is { with } else { "" };
    let parts = ghost.variables("main.gs", path).into_iter();
    let parts = parts.map(|it| {
        let marks = [mark(it.has_parts, "+"), mark(!it.can_change, "!")].concat();
        format!("{}{marks} {}", it.name, it.text)
    });
    parts.collect()
}

#[test]
fn everything_that_a_program_keeps_can_be_seen() {
    let mut ghost = ghost();
    assert_eq!(ghost.files(), ["main.gs"]);
    assert_eq!(
        shown(&mut ghost, &[]),
        [
            "Player+! class Player",
            "SIZE! 16",
            "player+ Player",
            "state State.Walking",
            "map+ {size: 4, \"two words\": [1, {deep: true}…",
            "a 1",
            "b 2",
            "nothing null",
            "text \"one\\ntwo\"",
            "door Promise",
            "itself+ [[...]]",
        ]
    );
    assert_eq!(
        shown(&mut ghost, &["player"]),
        ["name \"thing\"", "volume 7", "speed -1.5", "bag []", "id! 12", "health 3"]
    );
    assert_eq!(shown(&mut ghost, &["Player"]), ["made 1", "MOST! 4"]);
    assert_eq!(shown(&mut ghost, &["map", "two words", "1"]), ["deep true"]);
    assert_eq!(shown(&mut ghost, &["itself", "0", "0"]), ["0+ [[...]]"]);
    for path in [&["nobody"][..], &["player", "none"], &["map", "two words", "9"], &["a", "b"]] {
        assert!(shown(&mut ghost, path).is_empty(), "{path:?}");
    }
    let plain: Vec<_> =
        ghost.variables("main.gs", &["map"]).into_iter().map(|it| it.value).collect();
    assert_eq!(plain, [Some(4.into()), None, Some(Value::Null), Some(2.into())]);
    assert!(ghost.variables("other.gs", &[]).is_empty());
}

#[test]
fn what_can_be_seen_can_be_changed() {
    let mut ghost = ghost();
    let mut set = |path: &[&str], value: Value| {
        ghost.set_variable("main.gs", path, value).map_err(|fault| fault.message)
    };
    assert_eq!(set(&["a"], 10.into()), Ok(true));
    assert_eq!(set(&["player", "speed"], 3.into()), Ok(true));
    assert_eq!(set(&["Player", "made"], 9.into()), Ok(true));
    assert_eq!(set(&["map", "size"], "big".into()), Ok(true));
    assert_eq!(set(&["map", "5"], true.into()), Ok(true));
    assert_eq!(set(&["map", "two words", "1", "deep"], Value::List(Vec::new())), Ok(true));
    assert_eq!(set(&["map", "other"], 1.into()), Ok(false));
    assert_eq!(set(&["map", "two words", "2"], 1.into()), Ok(false));
    assert_eq!(set(&[], 1.into()), Ok(false));
    assert_eq!(
        set(&["SIZE"], 1.into()),
        Err("`SIZE` is a constant, so it can't be changed".into())
    );
    assert_eq!(
        set(&["player", "id"], 1.into()),
        Err("`id` is readonly, so it can't be changed".into())
    );
    assert_eq!(
        set(&["player", "speed"], "fast".into()),
        Err("`speed` has to be a number, got a string".into())
    );
    assert_eq!(
        ghost.evaluate("prompt", "get()").unwrap().unwrap(),
        "[16, 3, {size: \"big\", \"two words\": [1, {deep: []}], 5: true, sum: 2}, 10, 9]"
    );
}

#[test]
fn where_a_value_is_written_can_be_found() {
    let mut ghost = ghost();
    let mut written = |path: &[&str]| {
        let found = ghost.written("main.gs", path)?;
        assert_eq!((&*found.file, &PROGRAM[found.range]), ("main.gs", &*found.text));
        Some(found.text)
    };
    for (path, text) in [
        (&["SIZE"][..], "16"),
        (&["nothing"], "null"),
        (&["text"], "\"one\\ntwo\""),
        (&["player", "speed"], "-1.5"),
        (&["player", "name"], "\"thing\""),
        (&["player", "volume"], "7"),
        (&["Player", "made"], "0"),
        (&["map", "size"], "4"),
        (&["map", "two words", "0"], "1"),
        (&["map", "two words", "1", "deep"], "true"),
    ] {
        assert_eq!(written(path).as_deref(), Some(text), "{path:?}");
    }
    for path in [&["a"][..], &["player"], &["player", "health"], &["map", "sum"], &["map"], &["x"]]
    {
        assert_eq!(written(path), None, "{path:?}");
    }
}

#[test]
fn a_value_that_is_kept_in_the_code_is_what_instances_have() {
    let mut ghost = ghost();
    let path = ["player", "speed"];
    ghost.set_variable("main.gs", &path, 8.into()).unwrap();
    let found = ghost.written("main.gs", &path).unwrap();
    let mut text = PROGRAM.to_owned();
    text.replace_range(found.range, "8");
    ghost.reload("main.gs", &text).unwrap();
    assert_eq!(ghost.variables("main.gs", &["player"])[2].text, "8");
    let found = ghost.written("main.gs", &path).unwrap();
    assert_eq!((&*found.text, found.value), ("8", 8.into()));
}

#[test]
fn a_variable_with_a_type_only_takes_what_fits() {
    let mut ghost = Interpreter::new(std::io::sink());
    let program = "class Enemy {} type Level = \"easy\" | \"hard\";
                   let level: Level = \"easy\"; let speeds: list<number>? = [1]; let enemy: Enemy = new Enemy();";
    ghost.run("main.gs", program).unwrap();
    assert_eq!(shown(&mut ghost, &[]), ["level \"easy\"", "speeds+ [1]", "enemy Enemy"]);
    let mut set = |path: &[&str], value: Value| {
        ghost.set_variable("main.gs", path, value).map_err(|fault| fault.message)
    };
    assert_eq!(set(&["level"], "hard".into()), Ok(true));
    let wrong = "`level` has to be a `Level`, got \"none\"";
    assert_eq!(set(&["level"], "none".into()), Err(wrong.into()));
    assert_eq!(set(&["speeds"], Value::Null), Ok(true));
    assert_eq!(set(&["speeds"], Value::List(vec![2.into(), 3.into()])), Ok(true));
    let wrong =
        "`speeds` has to be a `list<number>` or null, but `speeds[0]` is a string, not a number";
    assert_eq!(set(&["speeds"], Value::List(vec!["a".into()])), Err(wrong.into()));
    let wrong = "`enemy` has to be an `Enemy`, got null";
    assert_eq!(set(&["enemy"], Value::Null), Err(wrong.into()));
    let found = ghost.evaluate("prompt", "[level, speeds, enemy is Enemy]").unwrap().unwrap();
    assert_eq!(found, "[\"hard\", [2, 3], true]");
}
