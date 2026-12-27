//! What an editor is told about programs that are being written.

use ghost_lang::host::Module;
use ghost_lang::{Checker, Meaning, Sort};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const GAME: &str = r#"import "ghost:math";
import { Village } from "village";

/// Who is played.
class Player {
  x = 120;
  speed: number = 90;
  bag = [];

  constructor(name) {
    this.name = name;
    this.home = new Village(3);
  }

  /// Goes as far as
  /// nothing is in the way.
  walk(village, dx, dy = 0) {
    let step = this.speed * dx;
    return village;
  }

  get size() { return 12; }
  private secret() {}
  static make() { return new Player("Ada"); }
}

const game = { player: null, village: new Village(2) };
let ada = Player.make();

function load() {
  game.player = new Player("Ada");
  game.score = 10;
  ada.walk(game.village, 1);
}
"#;

const VILLAGE: &str = r#"// Where everybody lives.

export class Village {
  houses = [];
  constructor(count) {}
  /// How many there are.
  count(): number { return this.houses.length(); }
}

export function build(plan, size) {}
let hidden = 1;
"#;

fn checker() -> Checker {
    let mut checker = Checker::for_editing();
    checker.set_directory("/nowhere");
    checker.add_module(
        "game",
        Module::new("canvas")
            .function("clear", 0, |_| Ok(().into()))
            .function("line", 4, |_| Ok(().into())),
    );
    checker.add_text("village.gs", VILLAGE);
    checker
}

/// What is suggested at the `|`, in the program above with this at its end.
fn suggested(written: &str) -> Vec<Meaning> {
    let text = format!("{GAME}{written}");
    let at = text.find('|').expect("there is a mark");
    checker().suggest("main.gs", &text.replace('|', ""), at)
}

fn names(found: &[Meaning]) -> Vec<&str> {
    found.iter().map(|it| it.name.as_str()).collect()
}

fn members(written: &str) -> String {
    names(&suggested(written)).join(" ")
}

const OF_PLAYER: &str = "bag home name size speed toString walk x";

#[test]
fn members_are_those_of_what_it_is() {
    for written in [
        "let bea = new Player(1);\nbea.|",
        "ada.|",
        "ada.w|",
        "game.player.|",
        "function draw(who) { who.| }\ndraw(ada);",
        "function find() { return ada; }\nfind().|",
        "let it = null;\nfunction set() { it = ada; }\nit.|",
        "ada?.|",
        "let them = true ? ada : null;\nthem.|;",
        "for (let i = 0; i < 3; i++) { ada.| }",
        "function a() {\n  ada.|\n  let x = 1;\n}",
        "if (ada.|",
        "print(1, ada.|",
        "for (let one in [ada]) { one.| }",
        "let all = [];\nall.push(ada);\nfor (let one in all) { one.| }",
        "let all = [new Player(1)];\nall[0].|",
        "let all = [new Player(1)];\nall.first().|",
    ] {
        assert_eq!(members(written), OF_PLAYER, "{written}");
    }
    assert_eq!(members("Player.|"), "make");
    assert_eq!(members("ada.home.|"), "count houses toString");
    assert_eq!(members("ada.walk(game.village).|"), "count houses toString");
    assert!(members("ada.bag.|").contains("concat"));
    assert!(members("ada.speed.|").contains("round"), "{}", members("ada.speed.|"));
    assert!(members("game.|").starts_with("player village score "), "{}", members("game.|"));
    assert!(members("math.|").contains("floor"));
}

#[test]
fn what_is_private_is_only_suggested_inside() {
    let inside = GAME.replace("return village;", "this.|");
    let at = inside.find('|').unwrap();
    let found = checker().suggest("main.gs", &inside.replace('|', ""), at);
    assert_eq!(names(&found).join(" "), "bag home name secret size speed toString walk x");
    // Also if the class could not be made as it is.
    let broken = "class A extends Nothing { x = 1; go() { this.| } }";
    let at = broken.find('|').unwrap();
    let found = checker().suggest("main.gs", &broken.replace('|', ""), at);
    assert_eq!(names(&found), ["go", "x"]);
}

#[test]
fn names_are_those_that_can_be_used() {
    let found =
        suggested("function draw(first, second) {\n  let third = 1;\n  |\n  let later = 2;\n}");
    let names = names(&found);
    assert_eq!(names[..3], ["third", "first", "second"]);
    for name in ["ada", "Player", "load", "draw", "math", "console", "while"] {
        assert!(names.contains(&name), "{name}: {names:?}");
    }
    assert!(!names.contains(&"later") && !names.contains(&"hidden") && !names.contains(&"step"));
    // What an import would bring says so.
    let import = |name: &str| {
        let it = found.iter().find(|it| it.name == name).unwrap();
        it.import.clone().unwrap_or_default()
    };
    assert_eq!(import("canvas"), "import \"game:canvas\";");
    assert_eq!(import("json"), "import \"ghost:json\";");
    assert_eq!(import("build"), "import { build } from \"village\";");
    assert_eq!(import("Village"), "");

    let found = suggested("new |");
    assert!(found.iter().all(|it| matches!(it.sort, Sort::Class | Sort::Module | Sort::File)));
    assert!(found.iter().any(|it| it.name == "Player"));
    let found = suggested("function a(b: |) {}");
    assert!(
        found.iter().any(|it| it.name == "number") && found.iter().any(|it| it.name == "Player")
    );
    let found = suggested("class Old extends |{ }");
    assert!(found.iter().any(|it| it.name == "Player") && !found.iter().any(|it| it.name == "ada"));
}

#[test]
fn imports_are_completed() {
    assert_eq!(members("import { | } from \"village\";"), "Village build");
    assert_eq!(members("import { Village, | } from \"village\";"), "build");
    assert_eq!(members("import { | } from \"game:canvas\";"), "clear line");
    let paths = members("import \"|\";");
    for path in ["village", "game:canvas", "ghost:math"] {
        assert!(paths.split(' ').any(|it| it == path), "{paths}");
    }
}

/// `@vendor/package` is kept for packages, so a file in such a folder is written another way.
#[test]
fn an_import_of_a_file_is_not_that_of_a_package() {
    let mut checker = checker();
    checker.lend_text("@kaidesu/tween.gs", "export class Tween {}");
    checker.add_text("other.gs", "import { Tween } from \"./@kaidesu/tween\"; new Tween();");
    let found = checker.suggest("main.gs", "import \"\";", 8);
    assert!(names(&found).contains(&"./@kaidesu/tween"), "{:?}", names(&found));
}

#[test]
fn nothing_is_suggested_where_a_name_is_made() {
    for written in ["let |", "function |() {}", "// |", "let x = \"|\";", "function a(|) {}"] {
        assert_eq!(members(written), "", "{written}");
    }
    let found = suggested("class Hero extends Player {\n  |\n}");
    assert!(names(&found).contains(&"walk") && names(&found).contains(&"static"));
}

/// If nothing is known, there are the names that something has.
#[test]
fn a_guess_says_that_it_is_one() {
    let found = suggested("function a(b) { b.lives = 3; b.| }");
    assert!(found.iter().all(|it| it.is_guess));
    for name in ["lives", "walk", "count"] {
        assert!(names(&found).contains(&name), "{:?}", names(&found));
    }
}

fn about(written: &str) -> Meaning {
    let text = format!("{GAME}{written}");
    let at = text.find('|').expect("there is a mark");
    checker().about("main.gs", &text.replace('|', ""), at).expect("it means something")
}

#[test]
fn a_name_says_what_it_is() {
    let walk = about("ada.wa|lk();");
    assert_eq!(walk.written, "walk(village, dx, dy = 0)");
    assert_eq!(walk.about, "Goes as far as\nnothing is in the way.");
    assert_eq!(
        (walk.of.as_str(), walk.holds.as_str(), walk.sort),
        ("Player", "Village", Sort::Method)
    );
    let (file, range) = walk.at.unwrap();
    assert_eq!((file.as_str(), &GAME[range]), ("main.gs", "walk"));

    let village = about("new Vill|age();");
    assert_eq!((village.written.as_str(), village.sort), ("class Village", Sort::Class));
    assert_eq!(village.about, "", "what is above it is about the file");
    let (file, range) = village.at.unwrap();
    assert_eq!((file.as_str(), &VILLAGE[range]), ("village.gs", "Village"));

    let count = about("ada.home.count|();");
    assert_eq!((count.written.as_str(), count.holds.as_str()), ("count(): number", "number"));
    assert_eq!(count.about, "How many there are.");
    let speed = about("ada.|speed;");
    assert_eq!((speed.written.as_str(), speed.holds.as_str()), ("speed: number = 90", "number"));
    let ada = about("a|da;");
    assert_eq!((ada.written.as_str(), ada.holds.as_str()), ("let ada = Player.make()", "Player"));
    assert_eq!(about("P|layer;").about, "Who is played.");
    assert_eq!(about("ma|th.floor(1);").written, "ghost:math");
    assert_eq!(about("math.fl|oor(1);").of, "ghost:math");
    // What comes with Ghost says what is on its page.
    assert_eq!(about("math.fl|oor(1);").about, "The next whole number below.");
    assert_eq!(about("game.sco|re;").holds, "number");
    let file = about("import \"vill|age\" as other;");
    assert_eq!((file.sort, file.about.as_str()), (Sort::File, "Where everybody lives."));
    let given = about("function a(one|: string) {}");
    assert_eq!((given.written.as_str(), given.sort), ("one: string", Sort::Parameter));
}

fn call(written: &str) -> Option<(String, usize)> {
    let text = format!("{GAME}{written}");
    let at = text.find('|').expect("there is a mark");
    let found = checker().call_at("main.gs", &text.replace('|', ""), at);
    found.map(|(meaning, index)| (meaning.written, index))
}

#[test]
fn a_call_says_what_it_takes() {
    let walk = "walk(village, dx, dy = 0)".to_owned();
    assert_eq!(call("ada.walk(|)"), Some((walk.clone(), 0)));
    assert_eq!(call("ada.walk(|"), Some((walk.clone(), 0)));
    assert_eq!(call("ada.walk(game.village, [1, 2], (3 + |"), Some((walk.clone(), 2)));
    assert_eq!(call("ada.walk(game.village, [1, 2], |);"), Some((walk.clone(), 2)));
    assert_eq!(call("ada.walk(math.floor(1), |);"), Some((walk, 1)));
    assert_eq!(call("ada.walk(math.floor(|), 1);"), Some(("floor(value)".into(), 0)));
    assert_eq!(call("new Player(|)"), Some(("Player(name)".into(), 0)));
    assert_eq!(call("load(|)"), Some(("function load()".into(), 0)));
    for written in
        ["if (|) {}", "function b(|) {}", "|", "ada.walk(1); |", "load(function() { | });"]
    {
        assert_eq!(call(written), None, "{written}");
    }
}

#[test]
fn a_file_lists_what_it_declares() {
    let entries = checker().outline("main.gs", GAME);
    let shown: Vec<String> =
        entries.iter().map(|it| format!("{}{}", " ".repeat(it.depth), it.meaning.name)).collect();
    let expected = "Player| x| speed| bag| constructor| walk| size| secret| make|game|ada|load";
    assert_eq!(shown.join("|"), expected);
    assert!(
        GAME[entries[5].whole.clone()].starts_with("walk(")
            && GAME[entries[5].whole.clone()].ends_with('}')
    );
}

/// Whatever is written so far, there is an answer and no panic.
#[test]
fn every_beginning_of_a_program_can_be_asked_about() {
    // The checker would not say so.
    let own = std::thread::current().id();
    let count = Arc::new(AtomicUsize::new(0));
    let (before, seen) = (std::panic::take_hook(), count.clone());
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == own {
            seen.fetch_add(1, Ordering::Relaxed);
        }
        before(info);
    }));
    for at in (0..GAME.len()).step_by(3) {
        let mut checker = checker();
        checker.suggest("main.gs", &GAME[..at], at);
        checker.add_text("village.gs", VILLAGE);
        checker.about("main.gs", &GAME[..at], at / 2);
        checker.call_at("main.gs", &GAME[..at], at);
        checker.outline("main.gs", &GAME[..at]);
        assert_eq!(count.load(Ordering::Relaxed), 0, "{}", &GAME[..at]);
    }
}

#[test]
fn what_is_lent_is_read_by_what_imports_it() {
    // Each needs the other, and what is on the disk says something else.
    let folder = std::env::temp_dir().join(format!("ghost-lent-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("b.gs"), "export class Old {}\n").unwrap();
    let a = "import { B } from \"b\";\nexport class A { b = new B(); go() {} }\n";
    let b = "import { A } from \"a\";\nexport class B { a = new A(); }\n";
    let main = "import { B } from \"b\";\nlet it = new B();\nit.a.go();\n";
    let mut checker = checker();
    checker.set_directory(&folder);
    for order in [["a.gs", "b.gs"], ["b.gs", "a.gs"]] {
        checker.lend_text("a.gs", a);
        checker.lend_text("b.gs", b);
        for path in order {
            checker.add_file(path).unwrap();
        }
        let found = checker.about("main.gs", main, main.find("go").unwrap()).unwrap();
        assert_eq!(found.at.unwrap().0, "a.gs");
    }
    // An answer has forgotten it.
    let found = checker.about("main.gs", main, main.find("B").unwrap());
    assert_eq!(found, None);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_tag_says_what_it_takes() {
    let card = "import { Row, bars } from \"ghost:terminal\";
/// Something with a title.
function Card({ title, stars = 0, children }) { return title; }
function Open({ look, ...rest }) { return rest; }
";
    for (written, expected) in [
        ("console.log(<Card | />);", "title stars"),
        ("console.log(<Card t|>a</Card>);", "title stars"),
        ("console.log(<Card title=\"a\" s|", "title stars"),
        ("console.log(<Card s|\n{title}\n</Card>);", "title stars"),
        ("console.log(<Open |/>);", "look"),
        ("console.log(<Row g|>a</Row>);", "align gap"),
        ("console.log(<card g|>a</card>);", ""),
    ] {
        assert_eq!(names(&suggested(&format!("{card}{written}"))).join(" "), expected, "{written}");
    }
    let found = suggested(&format!("{card}console.log(<Card>{{ada.|}}</Card>);"));
    assert!(names(&found).contains(&"walk"));
    let found = suggested(&format!("{card}console.log(<C| />);"));
    assert!(names(&found).contains(&"Card"));
    let found = about(&format!("{card}console.log(<Ca|rd title=\"\" />);"));
    assert_eq!(found.about, "Something with a title.");
    let found = about(&format!("{card}console.log(<Card st|ars={{1}} />);"));
    assert_eq!((found.sort, found.of.as_str()), (Sort::Parameter, "Card"));
    assert!(found.at.is_some());
}
