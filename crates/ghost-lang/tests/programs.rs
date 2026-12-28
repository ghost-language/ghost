//! Running programs that a file of cases cannot hold: enormous ones, endless
//! ones, and several in one interpreter.

use ghost_lang::color::Profile;
use ghost_lang::fault::Kind;
use ghost_lang::{Interpreter, Stopper};
use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::Duration;
use std::{env, fs, process, thread};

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
                "function down(n) {{ if (n > 1) {{ return down(n - 1); }} return 0; }}\n\
                 console.log(down({depth}));"
            ))
        };
        assert_eq!(nested(4096), "0\n");
        assert!(nested(4097).starts_with("stack overflow: "), "{}", nested(4097));
    });
}

#[test]
#[cfg_attr(miri, ignore = "takes minutes")]
fn callbacks_nest_to_a_limit() {
    on_a_small_stack(|| {
        let nested = |depth: usize| {
            run(&format!(
                "function down(n) {{ return n == 0 ? 0 : [n - 1].map(down)[0]; }}\n\
                 console.log(down({depth}));"
            ))
        };
        // A build that is not optimised runs out of its share of the stack first.
        assert_eq!(nested(if cfg!(debug_assertions) { 25 } else { 200 }), "0\n");
        assert!(nested(201).starts_with("stack overflow: "), "{}", nested(201));
    });
}

#[test]
#[cfg_attr(miri, ignore = "takes minutes")]
fn a_program_can_run_after_one_that_went_too_deep() {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    for _ in 0..3 {
        ghost.run("deep.gs", "function f() { return f(); }\nf();").unwrap_err();
        ghost.run("fine.gs", "let x = [1, 2];\nconsole.log(x);").unwrap();
    }
    assert_eq!(output.0.take(), b"[1, 2]\n[1, 2]\n[1, 2]\n");
}

#[test]
fn a_chain_of_operators_can_be_any_length() {
    let length = if cfg!(miri) { 500 } else { 100_000 };
    on_a_small_stack(move || {
        let sum = run(&format!("let x = 1;\nconsole.log(x{});", " + x".repeat(length)));
        assert_eq!(sum, format!("{}\n", length + 1));

        let list = "x[0]".to_string() + &".push(1)".repeat(length);
        let report = run(&format!("let x = [[]];\n{list};"));
        assert!(report.contains("number has no method `push`"), "{report:.200}");

        let both = run(&format!("let x = true;\nconsole.log(x{});", " and x".repeat(length)));
        assert_eq!(both, "true\n");
    });
}

#[test]
fn a_file_can_have_a_great_many_statements() {
    let count: u64 = if cfg!(miri) { 200 } else { 100_000 };
    // Different numbers, so that there are as many constants. All of it is
    // inside a loop, so that a jump has to cross it.
    let mut text = "let x = 0;\nfor (let i in 1 .. 2) {\n".to_string();
    for number in 0..count {
        text += &format!("x = x + {number};\n");
    }
    text += "}\nconsole.log(x);";
    assert_eq!(run(&text), format!("{}\n", count * (count - 1)));
}

#[test]
fn a_function_that_is_too_big_is_refused() {
    let count = if cfg!(miri) { return } else { 70_000 };
    let list = format!("let x = [{}];\nconsole.log(x.length());", "1, ".repeat(count));
    assert_eq!(run(&list), format!("{count}\n"));

    let arguments = format!("console.log(type({}));", "1, ".repeat(count));
    assert!(run(&arguments).starts_with("value error: "), "{:.200}", run(&arguments));
}

#[test]
fn a_running_program_can_be_stopped() {
    let endless = [
        "while (true) {}",
        "for (let i = 0; true; i++) { let x = i; }",
        "function a(n) { return n; }\nwhile (true) { a(1); }",
        // Nothing the program does about errors keeps it going.
        "while (true) { try { while (true) {} } catch {} }",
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
        ghost.run("main.gs", "for (let i = 0; i < 10; i++) {}").unwrap();
    }
}

#[test]
fn programs_do_not_see_the_names_of_the_one_before() {
    let mut ghost = Interpreter::new(io::sink());
    ghost.run("a.gs", "let x = 1;").unwrap();
    let faults = ghost.run("b.gs", "console.log(x);").unwrap_err();
    assert_eq!(faults[0].kind, Kind::Name);
}

#[test]
fn checking_a_program_does_not_run_it() {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    ghost.check("main.gs", "console.log(1);\nmissing;").unwrap();
    assert_eq!(ghost.check("main.gs", "let x = = 1;").unwrap_err()[0].kind, Kind::Syntax);
    assert!(output.0.take().is_empty());
}

/// A little of everything the machine does with memory, for Miri to watch.
#[test]
fn values_survive_what_is_done_to_them() {
    let text = r#"
let hooks = [];
for (let i = 0; i < 3; i++) {
	let n = i * 10;
	hooks.push(function(by = 1, ...rest) { n += by + rest.length(); i += 0; return n; });
}
for (let at, hook in hooks) { console.log(at, hook(), hook(5, 1, 2), hook(...[1, 2])); }

let counts = {a: 1, "b c": [1.5, null]};
counts.a += 4;
counts["z"] = {deep: counts["b c"]};
counts.z.deep[1] = "changed";
for (let key, value in counts) { console.log(`${key} is ${value}`); }

function up_from(x) { switch (x) { case 0, 1 { return x..3; } default { return null; } } }
let one = 0; let [first, second] = [up_from(1), "b" + "c"];
one = 0; {a: one} = counts;
console.log(first, second, one, -one / 2, one % 2 == 1 and !(one > 9));
let grown = [];
for (let i in 1 .. 40) { grown.push(grown.length()); }
console.log(grown[39], grown[-1], grown[40]);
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

/// Functions given to methods that change the very list being gone through.
#[test]
fn a_list_can_change_while_a_method_walks_it() {
    let text = r#"
let l = [1, 2, 3];
console.log(l.map(function(x) { l.push(x * 10); return l.shift(); }), l);
console.log(l.filter(function(x) { l.pop(); return x > 10; }), l);
let m = [4, 3, 2, 1];
console.log(m.sort(function(a, b) { m.pop(); return a - b; }), m);
let n = [[1], 2];
console.log(n.flatMap(function(x) { n.unshift([x]); return n; }).length(), n.flatten());
console.log([1, 2, 3].reduce(function(sum, x) { return [sum, x].map(function(y) { return y; }); }));
let r = [5, 6];
r.each(function(x) { r.insertAt(0, `${x}`.repeat(3)); r.removeAt(2); });
console.log(r, [r, r].unique(), r.concat(r).indexOf("666"));
console.log([[1, 2], [3, 4]] * [2] + [0.5, 1], "a-b".split("-").map(type));
let z = {};
for (let i in 1 .. 20) { z[i % 13] = `${i}`; }
for (let i in 1 .. 9) { z.remove(i); }
console.log(z, z.merge({b: z.keys()}).length());
"#;
    let expected = "\
[1, 2, 3] [10, 20, 30]
[20, 30] []
[1, 2, 3, 4] []
7 [2, 1, 1, 2]
[[1, 2], 3]
[\"666\", \"555\"] [[\"666\", \"555\"]] 0
[[2.5, 5], [6.5, 9]] [\"string\", \"string\"]
{10: \"10\", 11: \"11\", 12: \"12\", 0: \"13\"} 5
";
    assert_eq!(run(text), expected);
}

/// Instances whose fields change and stacks that grow while calls remember where
/// things were.
#[test]
fn instances_change_while_their_methods_run() {
    let text = r#"
trait Tagged { tags = []; tag(t) { this.tags.push(t); return this; } }
class Point {
    x = 0;
    a; b; c; d; e; f; last;
    constructor(x, y = this.x) { this.x = x; this.y = y; }
    add(other) { return new Point(this.x + other.x, this.y + other.y); }
    deep(n) { return n > 0 ? this.deep(n - 1) : this.x; }
}
class Named extends Point {
    use Tagged;
    name;
    label = `at ${this.x}`;
    copies = [1, 2].map(function(n) { return n + this.x; });
    constructor(...all) { super.constructor(...all); this.name = this.add(this).x; }
    deep(n) { let f = function() { return super.deep(n); }; return f() + 1; }
}
let points = [];
for (let i in 1 .. 12) {
    let p = i % 3 == 0 ? new Point(i) : new Named(i, i * 2);
    if (i % 4 == 0) { p.a = i; p.b = p.a; p.c = 3; p.d = 4; p.e = 5; p.f = 6; }
    p.x += 1;
    points.push(p);
}
let sum = 0;
for (let p in points) { sum += p.x + p.y; p.y = p.add(p).y; p.last = sum; }
console.log(sum, points.map(function(p) { return p is Named ? p.name : null; }), points[3].f, points[0].f, points[11].last);
let n = points[0];
console.log(n.deep(300), n.tag("a").tag("b").tags, points[1].tags, n.label, n.copies);
console.log([1, 2].map(n.deep), n.deep == n.deep);
"#;
    let expected = "\
186 [2, 4, null, 8, 10, null, 14, 16, null, 20, 22, null] 6 null 186
303 [\"a\", \"b\"] [] at 0 [1, 2]
[4, 5] true
";
    assert_eq!(run(text), expected);
}

/// What the parser accepts, the rest of Ghost can deal with.
#[test]
#[cfg_attr(miri, ignore = "takes minutes")]
fn programs_nest_to_a_limit() {
    let ways = [
        ("class A { static b() { ", "return 1; ", "} } "),
        ("class A { static b = ", "1", "; } "),
        ("let a = function() { ", "return 1; ", "}; "),
        ("if (true) { ", "let b = 1; ", "} "),
        ("for (let c in [1]) { ", "let b = 1; ", "} "),
        ("[", "1", "]"),
        ("`${", "1", "}`"),
    ];
    for (open, middle, close) in ways {
        let end = if close.ends_with(' ') { "" } else { ";" };
        let text = open.repeat(98) + middle + &close.repeat(98) + end;
        on_a_small_stack(move || {
            assert_eq!(run(&(text + "console.log(2);")), "2\n", "{open}");
        });
    }
}

/// Getters and `toString()` that call themselves end in a report.
#[test]
#[cfg_attr(miri, ignore = "takes minutes")]
fn getters_and_text_nest_to_a_limit() {
    let ways = [
        ("get a() { return this.a; }", "new A().a;"),
        ("set a(b) { this.a = b; }", "new A().a = 1;"),
        ("static get a() { return this.a; }", "A.a;"),
        ("toString() { return `${this}`; }", "console.log(new A());"),
        ("toString() { return [this].join(\"\"); }", "console.log(`${[new A()]}`);"),
        ("b = new A();", "new A();"),
        ("constructor() { new A(); }", "new A();"),
    ];
    for (member, used) in ways {
        on_a_small_stack(move || {
            let report = run(&format!("class A {{ {member} }} {used}"));
            assert!(report.starts_with("stack overflow: "), "{member}: {report}");
        });
    }
}

/// Getters, setters, static members and `toString()`, all of which run the program
/// from inside an instruction, on a stack that has to grow meanwhile.
#[test]
fn properties_and_text_call_back_into_the_program() {
    let text = r#"
import "ghost:ghost" as ghost;
interface Sized { size(); }
trait Named { get title() { return `<${this}>`; } }
abstract class Tree implements Sized {
    static made = [];
    static last = null;
    private static total = 0;
    constructor(readonly name, private children = []) { Tree.made.push(name); Tree.last = this; Tree.total += 1; }
    static count() { return this.total; }
    get depth() {
        let most = 0;
        for (let child in this.children) { let depth = child.depth; if (depth > most) { most = depth; } }
        return most + 1;
    }
    set depth(value) { if (value > 1) { this.children = [new Leaf(`${value}`)]; this.children[0].depth = value - 1; } }
    size() { return this.children.length() + 1; }
    toString() { return `${this.name}${this.children}`; }
}
class Leaf extends Tree {
    use Named;
    get depth() { return super.depth; }
    look(text) { return ghost.execute(text); }
}
let tree = new Leaf("root");
tree.depth = 40;
console.log(tree.depth, Tree.count(), Tree.made.length(), Leaf.last.name);
tree.depth = 3;
console.log(tree, [tree, {a: tree}], [tree, tree].join("+"), tree is Sized, tree is Named, 1 is Tree);
console.log(tree.look("this.depth + this.size();"), tree.title == tree.title, tree.size == tree.size);
let count = Tree.count;
for (let i in 1 .. 30) { let other = new Leaf(`${i}`, [tree]); other.depth = i % 4; }
console.log(count(), Leaf.last.depth);
"#;
    let expected = "\
40 40 40 2
root[3[2[]]] [root[3[2[]]], {a: root[3[2[]]]}] root[3[2[]]]+root[3[2[]]] true true false
5 true true
94 1
";
    assert_eq!(run(text), expected);
}

/// A folder of its own for a test, holding some files.
fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder = env::temp_dir().join(format!("ghost-{name}-{}", process::id()));
    fs::create_dir_all(&folder).unwrap();
    for (name, text) in files {
        fs::write(folder.join(name), text).unwrap();
    }
    folder
}

#[test]
fn an_interpreter_keeps_its_modules() {
    let files = [("count.gs", "console.log(`ran`);\nexport let n = 1;"), ("broken.gs", "nope();")];
    let folder = folder("keeps", &files);
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    ghost.set_directory(&folder);
    let program = "import { n } from \"count\";\nconsole.log(n);";
    ghost.run("main.gs", program).unwrap();
    ghost.run("main.gs", program).unwrap();
    assert_eq!(output.0.take(), b"ran\n1\n1\n");

    // One that failed is read again, and may be better by then.
    for _ in 0..2 {
        let faults = ghost.run("main.gs", "import \"broken\";").unwrap_err();
        assert_eq!(faults[0].kind, Kind::Name);
        assert_eq!(faults[0].trace[0].name.as_deref(), Some("import of `broken`"));
    }
    fs::write(folder.join("broken.gs"), "export const fine = true;").unwrap();
    ghost.run("main.gs", "import { fine } from \"broken\";\nconsole.log(fine);").unwrap();
    assert_eq!(output.0.take(), b"true\n");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn imports_nest_without_using_the_stack() {
    let count = if cfg!(miri) { 20 } else { 1000 };
    let names: Vec<_> = (0..=count).map(|index| format!("m{index}.gs")).collect();
    let texts: Vec<_> = (0..count)
        .map(|index| format!("import {{ last }} from \"m{}\";\nexport {{ last }};", index + 1))
        .chain(["export const last = 7;".to_string()])
        .collect();
    let files: Vec<_> =
        names.iter().zip(&texts).map(|(name, text)| (name.as_str(), text.as_str())).collect();
    let folder = folder("nest", &files);
    let place = folder.clone();
    on_a_small_stack(move || {
        let output = Output::default();
        let mut ghost = Interpreter::new(output.clone());
        ghost.set_directory(&place);
        ghost.run("main.gs", "import { last } from \"m0\";\nconsole.log(last);").unwrap();
        assert_eq!(output.0.take(), b"7\n");
    });
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_import_can_be_cut_short() {
    let folder = folder("cut", &[("slow.gs", "while (true) {}")]);
    let mut ghost = Interpreter::new(io::sink());
    ghost.set_directory(&folder);
    let stopper = ghost.stopper();
    stopper.stop();
    for _ in 0..2 {
        let faults = ghost.run("main.gs", "import \"slow\";").unwrap_err();
        assert_eq!(faults[0].message, "the program was stopped");
    }
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_host_can_set_the_seed() {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    let program = "import \"ghost:random\";\nconsole.log(random.integer(1, 1000000));";
    for _ in 0..2 {
        ghost.seed_random(7);
        ghost.run("main.gs", program).unwrap();
    }
    let printed = String::from_utf8(output.0.take()).unwrap();
    let numbers: Vec<_> = printed.lines().collect();
    assert_eq!(numbers[0], numbers[1]);
}

#[test]
fn ending_a_program_does_not_end_the_host() {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    let program = "import \"ghost:os\";\nconsole.log(os.args());\nos.exit(3, \"bye\");\nnope();";
    ghost.set_arguments(["main.gs", "a"]);
    assert_eq!(ghost.run("main.gs", program), Ok(()));
    assert_eq!(ghost.exit_status(), Some(3));
    assert_eq!(output.0.take(), b"[\"main.gs\", \"a\"]\nbye\n");
    ghost.run("main.gs", "1").unwrap();
    assert_eq!(ghost.exit_status(), None);
}

#[test]
fn a_host_can_reclaim_memory_between_runs() {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    for _ in 0..3 {
        let program = "class Node { constructor(next) { this.next = next; } }
            function chain(length) {
                let node = null;
                for (let i = 0; i < length; i++) { node = new Node(node); }
                return node;
            }
            let node = chain(1000);
            let length = 0;
            while (node != null) { length++; node = node.next; }
            console.log(length);";
        ghost.run("main.gs", program).unwrap();
        while !ghost.collect_for(Duration::ZERO) {}
        assert!(ghost.collect_for(Duration::ZERO), "there is nothing left to do");
    }
    assert_eq!(output.0.take(), b"1000\n1000\n1000\n");
}

#[test]
fn text_goes_on_where_a_program_ended() {
    let mut ghost = Interpreter::new(io::sink());
    assert_eq!(ghost.evaluate("prompt", "let x = [1];"), Ok(None));
    assert_eq!(ghost.evaluate("prompt", "x"), Ok(Some("[1]".to_owned())));
    ghost
        .run("main.gs", "class A { get() { return n; } }\nlet n = 1;\nlet a = new A();\nboom();")
        .unwrap_err();
    // What only the session holds has to survive a collection.
    for want in ["2", "3"] {
        while !ghost.collect_for(Duration::ZERO) {}
        assert_eq!(ghost.evaluate("prompt", "n += 1;"), Ok(None));
        assert_eq!(ghost.evaluate("prompt", "a.get()"), Ok(Some(want.to_owned())));
    }
    // A new program starts from nothing.
    ghost.run("main.gs", "").unwrap();
    assert_eq!(ghost.evaluate("prompt", "a").unwrap_err()[0].kind, Kind::Name);
    ghost.run("main.gs", "(").unwrap_err();
    assert_eq!(ghost.evaluate("prompt", "1"), Ok(Some("1".to_owned())));
}

#[test]
fn errors_that_are_not_caught_reach_the_host() {
    let mut ghost = Interpreter::new(io::sink());
    let program = "class Lost extends Error { constructor(x, cause) { super(x, cause); } }
        let caught = 0;
        for (let i = 0; i < 3; i++) { try { missing(); } catch { caught++; } caught++; }
        if (caught != 6) { throw new Error(\"it went on from the wrong place\"); }
        try { missing(); } catch (error) { throw new Lost(\"gone\", error); }";
    // The same again, to see that nothing is left over from the first.
    for _ in 0..2 {
        let faults = ghost.run("main.gs", program).unwrap_err();
        assert_eq!(faults[0].kind, Kind::Thrown);
        assert_eq!(faults[0].class.as_deref(), Some("Lost"));
        assert_eq!(faults[0].to_string(), "Lost: gone");
        assert_eq!(faults[0].cause.as_ref().unwrap().kind, Kind::Name);
    }
    assert_eq!(
        ghost.evaluate("prompt", "try { missing } catch (e) { e.kind }"),
        Ok(Some("name error".into()))
    );
}

#[test]
fn what_tests_find_out_reaches_the_host() {
    let mut ghost = Interpreter::new(io::sink());
    let program = "import { test } from \"ghost:test\";
        import \"ghost:os\";
        test(\"fine\", () => { console.log(\"one\"); });
        test(\"not fine\", () => { console.log(\"two\"); assert 1 + 1 == 3; });
        test(\"fine again\", () => {});";
    for (only, names) in
        [(None, vec!["fine", "not fine", "fine again"]), (Some("NOT"), vec!["not fine"])]
    {
        let found = ghost.test("main.test.gs", program, only);
        let ran: Vec<_> = found.tests.iter().map(|test| &*test.name).collect();
        assert_eq!((ran, found.skipped), (names.clone(), 3 - names.len()));
        assert!(found.faults.is_empty());
        let not_fine = found.tests.iter().find(|test| test.name == "not fine").unwrap();
        assert_eq!(not_fine.printed, "two\n");
        assert_eq!(not_fine.fault.as_ref().unwrap().kind, Kind::Assertion);
    }

    // A program that ends itself has not passed.
    let program = "import { test } from \"ghost:test\"; import \"ghost:os\";";
    for (end, outside) in [("test(\"ends\", () => { os.exit(0); });", 0), ("os.exit(0);", 1)] {
        let found = ghost.test("main.test.gs", &format!("{program}{end}"), None);
        let faults = found.tests.iter().filter_map(|test| test.fault.as_ref());
        let fault = faults.chain(&found.faults).next().unwrap();
        assert_eq!((fault.kind, found.faults.len()), (Kind::System, outside));
    }

    // Without anybody who asks, a test that fails is a program that fails.
    let program = "import { test } from \"ghost:test\"; test(\"no\", () => { assert false; });";
    assert_eq!(ghost.run("main.gs", program).unwrap_err()[0].kind, Kind::Assertion);
}

#[test]
fn a_program_that_only_calls_back_can_be_stopped() {
    let mut ghost = Interpreter::new(io::sink());
    let stopper = ghost.stopper();
    let timer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(30));
        stopper.stop();
    });
    // Without a loop, the only place to notice is where a method calls it.
    let program = "let list = (1 .. 1000);
        function all(next) { return function(n) { list.each(next); }; }
        all(all(all(all(function(n) { }))))(0);";
    let faults = ghost.run("main.gs", program).unwrap_err();
    assert_eq!(faults[0].kind, Kind::System, "{}", faults[0].message);
    timer.join().unwrap();
}

#[test]
fn a_sleeping_program_can_be_stopped() {
    let mut ghost = Interpreter::new(io::sink());
    let stopper = ghost.stopper();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(30));
        stopper.stop();
    });
    let faults = ghost.run("main.gs", "import \"ghost:os\";\nos.sleep(60000);").unwrap_err();
    assert_eq!(faults[0].kind, Kind::System);
}

#[test]
#[cfg_attr(miri, ignore = "uses files")]
fn a_file_that_is_not_text_is_refused() {
    let folder = env::temp_dir().join(format!("ghost-bytes-{}", process::id()));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("data"), b"text\xff").unwrap();
    let mut ghost = Interpreter::new(io::sink());
    ghost.set_directory(&folder);
    let faults = ghost.run("main.gs", "import \"ghost:file\";\nfile.read(\"data\");").unwrap_err();
    fs::remove_dir_all(&folder).unwrap();
    assert!(faults[0].message.ends_with("it is not text from byte 4 on"), "{}", faults[0].message);
}

/// Sends a request on a connection of its own and reads all of the answer.
fn ask(port: u16, request: &str) -> String {
    let mut stream = connect(port);
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// Connects to a server that may still have to begin.
fn connect(port: u16) -> TcpStream {
    let started = std::time::Instant::now();
    loop {
        match TcpStream::connect(("localhost", port)) {
            Ok(stream) => return stream,
            Err(why) if started.elapsed() > Duration::from_secs(20) => panic!("{why}"),
            Err(_) => thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// Listens as a server does: on every address, those of IPv6 if there are any.
fn listen(port: u16) -> TcpListener {
    TcpListener::bind(("::", port)).or_else(|_| TcpListener::bind(("0.0.0.0", port))).unwrap()
}

/// A port nothing is listening on. It is below those that a system gives to whoever asks for any,
/// so that no other test comes by it first.
fn free_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let is_free = |port: &u16| TcpListener::bind(("0.0.0.0", *port)).is_ok();
    let mut ports = (0..10_000).map(|_| 10_000 + NEXT.fetch_add(1, Ordering::Relaxed) % 10_000);
    ports.find(is_free).expect("no port is free")
}

#[test]
#[cfg_attr(miri, ignore = "there is no network")]
fn a_host_can_end_a_server() {
    let port = free_port();
    let is_over = Arc::new(AtomicBool::new(false));
    let done = is_over.clone();
    let client = thread::spawn(move || {
        // Several on one connection, the last of which closes it.
        let get = |path: &str| format!("GET /{path} HTTP/1.1\r\nHost: x\r\n\r\n");
        let requests = get("page") + &get("wrong") + &get("page") + "HEAD /page HTTP/1.0\r\n\r\n";
        let answers = ask(port, &requests);
        // It is told while this one waits, which gets its answer all the same.
        let slow = thread::spawn(move || ask(port, "GET /slow HTTP/1.1\r\nHost: x\r\n\r\n"));
        thread::sleep(Duration::from_millis(100));
        done.store(true, Ordering::Relaxed);
        (answers, slow.join().unwrap())
    });

    let (output, reports) = (Output::default(), Output::default());
    let mut ghost = Interpreter::new(output.clone());
    ghost.set_reports(reports.clone(), Profile::Plain);
    ghost.stop_serving_when(move || is_over.load(Ordering::Relaxed));
    let program = format!(
        "import {{ Route, listen }} from \"ghost:http\";
        import {{ wait }} from \"ghost:timer\";
        let count = 0;
        Route.get(\"/page\", () => {{ count++; return `<p> ${{count}}\\n`; }});
        Route.get(\"/wrong\", () => missing());
        Route.get(\"/slow\", async () => {{ await wait(300); return \"slow\"; }});
        listen({port});
        console.log(\"ready\");"
    );
    ghost.run("main.gs", &program).unwrap();
    assert_eq!(ghost.exit_status(), Some(0));
    assert_eq!(output.0.take(), b"ready\n");
    let reports = String::from_utf8(reports.0.take()).unwrap();
    assert!(reports.starts_with("name error: there is no variable called `missing`"), "{reports}");

    let (answers, slow) = client.join().unwrap();
    let statuses: Vec<_> = answers.lines().filter(|line| line.starts_with("HTTP/")).collect();
    let fine = "HTTP/1.1 200 OK";
    assert_eq!(statuses, [fine, "HTTP/1.1 500 Internal Server Error", fine, "HTTP/1.0 200 OK"]);
    assert!(answers.contains("\r\n\r\n<p> 1\nHTTP/1.1 500"), "{answers}");
    assert!(answers.contains("\r\n\r\n<p> 2\nHTTP/1.0 200"), "{answers}");
    assert!(answers.ends_with("\r\n\r\n"), "{answers}");
    assert!(slow.ends_with("\r\n\r\nslow"), "{slow}");
    // Someone else can have the port now.
    listen(port);
}

#[test]
#[cfg_attr(miri, ignore = "there is no network")]
fn answers_in_pieces_go_over_the_network() {
    let port = free_port();
    let is_over = Arc::new(AtomicBool::new(false));
    let done = is_over.clone();
    let client = thread::spawn(move || {
        let get = |minor| format!("GET / HTTP/1.{minor}\r\nHost: x\r\n\r\n");
        // After one with marks another can follow, and after one without them nothing.
        let answers =
            ask(port, &(get(1) + "HEAD / HTTP/1.1\r\nHost: x\r\n\r\n" + &get(0) + &get(1)));
        done.store(true, Ordering::Relaxed);
        answers
    });

    let mut ghost = Interpreter::new(Output::default());
    ghost.stop_serving_when(move || is_over.load(Ordering::Relaxed));
    let program = format!(
        "import {{ Route, listen }} from \"ghost:http\";
        import {{ wait }} from \"ghost:timer\";
        function pieces() {{ yield \"one\"; yield wait(1); yield \"two!\"; }}
        Route.get(\"/\", pieces);
        listen({port});"
    );
    ghost.run("main.gs", &program).unwrap();

    let answers = client.join().unwrap();
    let mut parts = answers.split("\r\n\r\n");
    let mut part = || parts.next().unwrap_or_default().to_ascii_lowercase();
    let is_marked = |head: &str| head.contains("transfer-encoding: chunked");
    let (marked, body) = (part(), part());
    assert!(is_marked(&marked) && !marked.contains("content-length"), "{answers}");
    assert_eq!(body, "3\r\none\r\n4\r\ntwo!\r\n0");
    let head = part();
    assert!(head.starts_with("http/1.1 200") && !head.contains("content-length"), "{answers}");
    let old = part();
    assert!(old.starts_with("http/1.0 200") && !is_marked(&old), "{answers}");
    assert_eq!((part().as_str(), parts.next()), ("onetwo!", None));
}

#[test]
#[cfg_attr(miri, ignore = "there is no network")]
fn a_socket_is_agreed_on_first() {
    let port = free_port();
    let is_over = Arc::new(AtomicBool::new(false));
    let done = is_over.clone();
    let client = thread::spawn(move || {
        // The example of the RFC, §1.3, and after it the word "Hello" and a goodbye, both masked.
        let head = "GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
            Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
        let words = "\u{1}\u{5}\0\0\0\0Hello\u{8}\0\0\0\0\0";
        let mut bytes = (head.to_owned() + words).into_bytes();
        // What begins a message, and what says that it is masked, are no characters.
        for place in [0, 1, 11, 12] {
            bytes[head.len() + place] |= 0x80;
        }
        let mut stream = connect(port);
        stream.write_all(&bytes).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        done.store(true, Ordering::Relaxed);
        answer
    });

    let mut ghost = Interpreter::new(Output::default());
    ghost.stop_serving_when(move || is_over.load(Ordering::Relaxed));
    let program = format!(
        "import {{ Route, listen, socket }} from \"ghost:http\";
        Route.get(\"/\", () => socket(async (client) => {{ await client.read(); }}));
        listen({port});"
    );
    ghost.run("main.gs", &program).unwrap();

    let answer = client.join().unwrap();
    let text = String::from_utf8_lossy(&answer).to_ascii_lowercase();
    assert!(text.starts_with("http/1.1 101 switching protocols\r\n"), "{text}");
    assert!(text.contains("\r\nconnection: upgrade\r\n"), "{text}");
    assert!(text.contains("\r\nsec-websocket-accept: s3pplmbitxaq9kygzzhzrbk+xoo=\r\n"), "{text}");
    assert!(answer.ends_with(b"\r\n\r\n\x88\0") || answer.ends_with(b"\x88\x02\x03\xe8"), "{text}");
}

#[test]
#[cfg_attr(miri, ignore = "there is no network")]
fn a_server_stops_with_its_program() {
    let serve = |answer: &str, after: &str| {
        let port = free_port();
        let client = (!answer.is_empty())
            .then(|| thread::spawn(move || ask(port, "GET / HTTP/1.1\r\nHost: x\r\n\r\n")));
        let mut ghost = Interpreter::new(Output::default());
        let program = format!(
            "import {{ Route, listen }} from \"ghost:http\";\nimport \"ghost:os\";
            Route.get(\"/\", () => {{ {answer} }});
            listen({port});
            {after}"
        );
        let outcome = ghost.run("main.gs", &program);
        let answer = client.map(|client| client.join().unwrap());
        (outcome.err().map(|faults| faults[0].message.clone()), ghost.exit_status(), answer)
    };
    assert_eq!(serve("os.exit(3);", ""), (None, Some(3), Some(String::new())));
    let fault = Some("there is no variable called `missing`".to_owned());
    assert_eq!(serve("", "missing();"), (fault, None, None));
}

#[test]
#[cfg_attr(miri, ignore = "there is no network")]
fn a_server_goes_on_while_a_request_waits() {
    let port = free_port();
    let done = Arc::new(AtomicBool::new(false));
    let is_over = done.clone();
    let get = move |path: &str| {
        let answer = ask(port, &format!("GET /{path} HTTP/1.0\r\nHost: x\r\n\r\n"));
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        (head.contains("200 OK"), body.to_owned())
    };
    // Neither can answer without the other, whichever is first.
    let client = thread::spawn(move || {
        let first = thread::spawn(move || get("first"));
        let second = get("second");
        let answers = [first.join().unwrap(), second, get("fails"), get("third")];
        done.store(true, Ordering::Relaxed);
        answers
    });

    let reports = Output::default();
    let mut ghost = Interpreter::new(Output::default());
    ghost.set_reports(reports.clone(), Profile::Plain);
    ghost.stop_serving_when(move || is_over.load(Ordering::Relaxed));
    let program = format!(
        "import {{ Route, listen }} from \"ghost:http\";
        import {{ wait }} from \"ghost:timer\";
        const [asked, answer] = [new Promise(), new Promise()];
        Route.get(\"/first\", async () => {{ asked.resolve(); return await answer; }});
        Route.get(\"/second\", async () => {{
            await asked;
            answer.resolve(\"from two\");
            await wait(1);
            return \"two\";
        }});
        async function save() {{ await wait(1); null.size; }}
        Route.get(\"/fails\", async () => {{ await wait(1); missing(); }});
        Route.get(\"/third\", async () => {{ save(); await wait(20); return \"saved\"; }});
        listen({port});"
    );
    ghost.run("main.gs", &program).unwrap();
    let answers = client.join().unwrap();
    let want = [
        (true, "from two"),
        (true, "two"),
        (false, "500 Internal Server Error\n"),
        (true, "saved"),
    ];
    assert_eq!(answers, want.map(|(is_fine, body)| (is_fine, body.to_owned())));
    let reports = String::from_utf8(reports.0.take()).unwrap();
    for message in ["there is no variable called `missing`", "null has no property `size`"] {
        assert!(reports.contains(message), "{reports}");
    }
}

#[test]
fn functions_pause_and_go_on() {
    let output = Output::default();
    let mut ghost = Interpreter::new(output.clone());
    let program = "import { wait } from \"ghost:timer\";
        function each(items) { for (let item in items) { yield [item]; } }
        function pairs(items) { for (let [item] in each(items)) { yield item; yield item * 2; } }
        async function add(n) {
            let sum = 0;
            const more = () => { sum += n; return sum; };
            for (let i in pairs([1, 2])) { await wait(0); more(); sum += i; }
            if (n > 2) { throw new Error(`${n} is too many`); }
            return [sum, ...pairs([n])];
        }
        async function deep(n) { return n == 0 ? await add(1) : await deep(n - 1); }
        console.log(await Promise.all([add(1), deep(9), add(2)]));
        try { await Promise.all([add(1), add(3)]); } catch (error) { console.log(error.message); }
        const steps = pairs([5]);
        console.log(steps.next(), await steps.next(), steps.next());
        console.log([3, 4].map(n => [...pairs([n])]));";
    ghost.run("main.gs", program).unwrap();
    let want = "[[13, 1, 2], [13, 1, 2], [17, 2, 4]]\n3 is too many\n5 10 null\n[[3, 6], [4, 8]]\n";
    assert_eq!(String::from_utf8(output.0.take()).unwrap(), want);

    // The same with a host that gives it its turns, and one that goes away in the middle.
    ghost.begin("main.gs", program).unwrap();
    for _ in 0..3 {
        assert!(ghost.turn(Duration::from_millis(1)).unwrap());
    }
    ghost.begin("main.gs", program).unwrap();
    while ghost.turn(Duration::from_millis(1)).unwrap() {}
    assert_eq!(String::from_utf8(output.0.take()).unwrap(), want);
}
