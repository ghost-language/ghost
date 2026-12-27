//! What a program written in Rust can add to Ghost, and how the two call each other.

use ghost_lang::color::Profile;
use ghost_lang::fault::{Fault, Kind};
use ghost_lang::host::{Answer, BinaryOp, Class, Kept, Module, Value};
use ghost_lang::render::Call;
use ghost_lang::{Checker, Interpreter};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Counts how many there are.
struct Ball {
    size: Cell<f64>,
    others: RefCell<Vec<Rc<Ball>>>,
    alive: Rc<Cell<i32>>,
}

impl Drop for Ball {
    fn drop(&mut self) {
        self.alive.set(self.alive.get() - 1);
    }
}

struct Wall;

#[derive(Default)]
struct World {
    alive: Rc<Cell<i32>>,
    listeners: Rc<RefCell<Vec<Kept>>>,
    time: Rc<Cell<i64>>,
}

impl World {
    fn interpreter(&self) -> Interpreter {
        let alive = self.alive.clone();
        let ball = Class::<Ball>::new("Ball", "a ball")
            .made_by(1..=2, move |call| {
                let size = call.number(0)?;
                if size <= 0.0 {
                    let fault = call.fault_about(0, Kind::Value, "needs a size above zero");
                    return Err(fault.with_help("try `new Ball(1)`").into());
                }
                alive.set(alive.get() + 1);
                let others = RefCell::default();
                Ok(Ball { size: Cell::new(size), others, alive: alive.clone() })
            })
            .method("grow", 1, |ball, call| {
                ball.size.set(ball.size.get() + call.number(0)?);
                Ok(Value::object(ball.clone()))
            })
            .method("meet", 1, |ball, call| {
                ball.others.borrow_mut().push(call.object(0)?);
                Ok(Value::Null)
            })
            .method("others", 0, |ball, _| {
                let others = ball.others.borrow();
                Ok(others.iter().map(|ball| Value::object(ball.clone())).collect::<Vec<_>>().into())
            })
            .method("change", 1, |ball, call| {
                let answer = call.call(&call.function(0)?, &[ball.size.get().into()])?;
                let Value::Decimal(size) = answer else {
                    return Err(call.fault(Kind::Type, "needs a decimal back").into());
                };
                ball.size.set(size);
                Ok(Value::Null)
            })
            .property("size", |ball, _| Ok(ball.size.get().into()))
            .text(|ball| format!("Ball of {}", ball.size.get()))
            .weight(|_| 1000);
        let wall = Class::<Wall>::new("Wall", "a wall");
        let listeners = self.listeners.clone();
        let time = self.time.clone();
        let world = Module::new("world")
            .function("echo", 1, |call| call.value(0))
            .function("sum", 0.., |call| {
                Ok(call.all_numbers()?.iter().fold(0.0, |a, b| a + b).into())
            })
            .function("total", 1, |call| Ok(call.list_of_numbers(0)?.iter().sum::<f64>().into()))
            .function("mode", 1, |call| {
                Ok(Value::Integer(call.one_of(0, &["loop", "once", "bounce"])? as i64))
            })
            .function("write", 1, |call| Ok(call.text(0)?.into()))
            .function("listen", 1, move |call| {
                listeners.borrow_mut().push(call.function(0)?);
                Ok(Value::Null)
            })
            .function("wall", 0, |_| Ok(Value::object(Rc::new(Wall))))
            .function("lost", 0, |_| Ok(Value::object(Rc::new(String::new()))))
            .function("break", 0, |_| panic!("on purpose"))
            .property("time", move |_| Ok(time.get().into()))
            .class(ball)
            .class(wall);
        let mut ghost = Interpreter::new(std::io::sink());
        ghost.add_module("game", world);
        ghost.add_module("game", Module::new("empty"));
        ghost
    }
}

const IMPORTS: &str = "import { Ball, Wall } from \"game:world\";\nimport \"game:world\";\n";

/// What a program answers with its last expression, as it is written.
fn answer(text: &str) -> String {
    let world = World::default();
    let mut ghost = world.interpreter();
    ghost.run("imports", IMPORTS).expect("the imports work");
    match ghost.evaluate("main.gs", text) {
        Ok(answer) => answer.unwrap_or("null".into()),
        Err(faults) => match &faults[0].help {
            Some(help) => format!("{} | {help}", faults[0]),
            None => faults[0].to_string(),
        },
    }
}

#[test]
fn programs_use_what_a_host_adds() {
    for (text, want) in [
        ("world.sum(1, 2.5, 3)", "6.5"),
        ("world.sum()", "0"),
        ("world.total([1, 2, 3])", "6"),
        ("world.time", "0"),
        ("world.mode(\"once\")", "1"),
        ("new Ball(2).size", "2"),
        ("new world.Ball(2).size", "2"),
        ("new Ball(...[2, 3]).grow(1).grow(1).size", "4"),
        ("let ball = new Ball(2); ball.change(x => x * 1.5); ball.size", "3"),
        ("let ball = new Ball(1); ball.meet(new Ball(5)); ball.others()", "[Ball of 5]"),
        ("`${new Ball(2)}`", "Ball of 2"),
        ("new Ball(2).toString()", "Ball of 2"),
        ("world.wall()", "Wall"),
        ("type(new Ball(2))", "ball"),
        ("type(Ball)", "class"),
        ("new Ball(2) is Ball", "true"),
        ("world.wall() is Ball", "false"),
        ("3 is Ball", "false"),
        ("let ball = new Ball(1); ball == ball.grow(1)", "true"),
        ("new Ball(1) == new Ball(1)", "false"),
        ("let ball = new Ball(1); [ball].contains(ball)", "true"),
        ("Ball == world.Ball", "true"),
        ("let { size } = new Ball(3); size", "3"),
        ("world.sum == world.sum", "true"),
        ("[5, 6].map(world.sum)", "[5, 7]"),
    ] {
        assert_eq!(answer(text), want, "{text}");
    }
}

#[test]
fn values_come_back_as_they_went() {
    for text in
        ["null", "true", "12", "1.5", "\"text\"", "[1, [2, {a: 3}], \"b\"]", "{a: 1, 2: [null]}"]
    {
        let answer = answer(&format!("world.echo({text})"));
        assert_eq!(answer, text.trim_matches('"'), "{text}");
    }
    assert_eq!(answer("let f = () => 1; world.echo(f) == f"), "true");
    assert_eq!(answer("world.echo(new Bytes([1, 255]))"), "Bytes [01 ff]");
    assert_eq!(answer("let s = new Set([1]); world.echo(s) == s"), "true");
    assert_eq!(answer("class A {} let a = new A(); world.echo([a])[0] == a"), "true");
    assert_eq!(answer("let b = new Ball(1); world.echo({b: b}).b == b"), "true");
    assert_eq!(
        answer("let all = []; all.push(all); world.echo(all)"),
        "value error: lists and maps can't be more than 100 deep here"
    );
}

#[test]
fn reports_name_what_the_host_added() {
    for (text, want) in [
        (
            "world.sum(1, \"2\")",
            "argument error: `world.sum()` expects argument 2 to be a number, got a string",
        ),
        ("world.echo()", "argument error: `world.echo()` expects 1 argument, got 0"),
        ("new Ball()", "argument error: `new Ball()` expects between 1 and 2 arguments, got 0"),
        (
            "new Ball(1).meet(world.wall())",
            "argument error: `ball.meet()` expects argument 1 to be a ball, got a wall",
        ),
        ("new Ball(0)", "value error: `new Ball()` needs a size above zero | try `new Ball(1)`"),
        (
            "world.mode(\"onec\")",
            "value error: `world.mode()` expects \"loop\", \"once\" or \"bounce\", got \"onec\" \
             | did you mean \"once\"?",
        ),
        (
            "world.total([1, null])",
            "argument error: `world.total()` expects argument 1 to be a list of numbers, \
             got null at index 1",
        ),
        (
            "new Ball(1).gorw(1)",
            "property error: a ball has no method `gorw` | did you mean `grow()`?",
        ),
        (
            "new Ball(1).siez",
            "property error: a ball has no property `siez` | did you mean `size`?",
        ),
        (
            "new Ball(1).grow",
            "property error: a ball has no property `grow` | it is a method, so call it: `grow()`",
        ),
        (
            "new Ball(1).size = 3;",
            "type error: can't set a property on a ball | properties can be set on class \
             instances and on maps",
        ),
        (
            "world.tiem",
            "property error: module `world` has no property `tiem` | did you mean `world.time`?",
        ),
        ("new Wall()", "type error: `Wall` can't be made with `new`"),
        (
            "class Big extends Ball {}",
            "type error: can't extend `Ball`, which is not written in Ghost",
        ),
        ("new Ball(1) + 1", "type error: can't add a ball and a number"),
        (
            "empty.x",
            "name error: there is no variable called `empty` | `empty` is not a global — import \
             it: `import \"game:empty\"`",
        ),
        ("world.lost()", "internal error: an instance was handed over whose class is in no module"),
    ] {
        assert_eq!(answer(text), want, "{text}");
    }
}

#[test]
fn a_host_can_draw_a_report_itself() {
    let program = "let grow = function(ball) {\n    ball.grow(\"big\");\n};\n\ngrow(new Ball(1));";
    let mut ghost = World::default().interpreter();
    ghost.run("imports", IMPORTS).expect("the imports work");
    let faults = ghost.evaluate("main.gs", program).unwrap_err();
    let parts = ghost.parts(&faults[0]);
    assert_eq!(parts.badge, "ARGUMENT ERROR");
    let code = parts.code.expect("it happened somewhere");
    assert_eq!((code.file.as_str(), code.line), ("main.gs", 2));

    let [Call::Made { name, place, code: Some(call) }] = &parts.calls[..] else {
        panic!("{:?}", parts.calls);
    };
    assert_eq!((name.as_str(), place.as_str(), call.line), ("grow()", "main.gs:5", 5));
    let line = call.lines.iter().find(|line| line.number == 5).unwrap();
    assert_eq!(line.between(call.marks[0].from, call.marks[0].to), "grow");
    let whole: String = line.pieces().into_iter().map(|(_, text, _)| text).collect();
    assert_eq!(whole, "grow(new Ball(1));");
}

#[test]
fn programs_catch_what_a_host_refuses() {
    let caught = "let was; try { new Ball(0); } catch (e) { was = e.message; } was";
    assert_eq!(answer(caught), "`new Ball()` needs a size above zero");
    let thrown = "let was; try { new Ball(1).change(() => { throw new Error(\"no\"); }); } \
                  catch (e) { was = e.message; } was";
    assert_eq!(answer(thrown), "no");
}

#[test]
fn a_host_that_panics_does_not_take_the_program_with_it() {
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let answer = answer("try { world.break(); } catch (e) { 1; }");
    std::panic::set_hook(quiet);
    let want = "internal error: `world.break()` stopped unexpectedly | this is a bug in what \
                runs your program, not in the program itself";
    assert_eq!(answer, want);
}

#[test]
fn a_host_calls_the_program() {
    let world = World::default();
    let mut ghost = world.interpreter();
    assert!(!ghost.declares("update"));
    let text = "import \"game:world\";
        let total = 0;
        let number = 5;
        function update(dt, scale = 2) { total += dt * scale; return total; }
        function fail() { return missing; }
        function broken() { return update(null); }
        world.listen(name => { total += 100; return `hello ${name}`; });";
    ghost.run("main.gs", text).unwrap();

    assert!(ghost.declares("update"));
    assert!(!ghost.declares("number"), "it is not a function");
    assert!(!ghost.declares("nothing"));
    assert_eq!(ghost.call("update", &[1.5.into()]), Ok(Value::Decimal(3.0)));
    assert_eq!(ghost.call("update", &[1.into(), 1.into()]), Ok(Value::Decimal(4.0)));

    let listener = world.listeners.borrow()[0].clone();
    assert!(listener.is_function());
    assert_eq!(ghost.call_kept(&listener, &["you".into()]), Ok("hello you".into()));
    assert_eq!(ghost.evaluate("prompt", "total"), Ok(Some("104".into())));

    let fault = ghost.call("update", &[]).unwrap_err();
    assert_eq!(fault.message, "`update()` expects at least 1 argument, got 0");
    let fault = ghost.call("nothing", &[]).unwrap_err();
    assert_eq!(fault.message, "there is no variable called `nothing`");
    let fault = ghost.call("broken", &[]).unwrap_err();
    assert_eq!(fault.trace.len(), 1, "{:?}", fault.trace);
    let position = fault.position.expect("it is somewhere");
    assert_eq!(ghost.sources().describe(position).unwrap(), "main.gs:4:54");
    let report = ghost.render(&fault, Profile::Plain);
    assert!(report.contains("function update(dt"), "{report}");

    // One it kept from a program goes on working after another has run.
    ghost.run("other.gs", "let total = 1;").unwrap();
    assert!(!ghost.declares("update"));
    assert_eq!(ghost.call_kept(&listener, &[1.into()]), Ok("hello 1".into()));
}

#[test]
fn a_call_can_end_the_program() {
    let mut ghost = Interpreter::new(std::io::sink());
    let text = "import \"ghost:os\"; function quit() { os.exit(3); } function on() {}";
    ghost.run("main.gs", text).unwrap();
    assert_eq!(ghost.call("quit", &[]), Ok(Value::Null));
    assert_eq!(ghost.exit_status(), Some(3));
    ghost.call("on", &[]).unwrap();
    assert_eq!(ghost.exit_status(), None);
}

#[test]
fn a_kept_value_belongs_to_one_interpreter() {
    let world = World::default();
    let mut first = world.interpreter();
    first.run("main.gs", "function f() {}").unwrap();
    let kept = first.function("f").unwrap();
    let mut second = world.interpreter();
    let fault = second.call_kept(&kept, &[]).unwrap_err();
    assert_eq!(fault.kind, Kind::Internal);
    drop(first);
    assert_eq!(second.call_kept(&kept, &[]).unwrap_err().kind, Kind::Internal);
}

#[test]
fn what_is_no_longer_used_is_freed() {
    let world = World::default();
    let mut ghost = world.interpreter();
    let rounds = if cfg!(miri) { 20 } else { 20_000 };
    let text = "import { Ball } from \"game:world\";
        import \"game:world\";
        let one = new Ball(1);
        function many(count) {
            let last;
            for (let i in 1..count) {
                last = new Ball(i);
                last.meet(one);
                last.change(size => { let list = [size]; return list[0] + 0.5; });
            }
            return last;
        }
        function listen() { let mine = [1, 2, 3]; world.listen(() => mine); }";
    ghost.run("main.gs", text).unwrap();
    let answer = ghost.call("many", &[Value::Integer(rounds)]).unwrap();
    let Value::Object(ball) = &answer else { panic!("{answer:?}") };
    assert_eq!(ball.get::<Ball>().unwrap().size.get(), rounds as f64 + 0.5);
    assert!(ball.get::<Wall>().is_none());
    if !cfg!(miri) {
        assert!(world.alive.get() < rounds as i32 / 2, "{}", world.alive.get());
    }

    // What a host keeps is not.
    ghost.call("listen", &[]).unwrap();
    ghost.call("many", &[Value::Integer(rounds)]).unwrap();
    while !ghost.collect_for(std::time::Duration::from_millis(1)) {}
    let listener = world.listeners.borrow_mut().pop().unwrap();
    let want = Value::List(vec![1.into(), 2.into(), 3.into()]);
    assert_eq!(ghost.call_kept(&listener, &[]), Ok(want));

    drop((listener, answer, ghost));
    assert_eq!(world.alive.get(), 0);
}

#[test]
#[should_panic(expected = "there is a module `game:world` already")]
fn a_module_has_a_name_of_its_own() {
    let mut ghost = World::default().interpreter();
    ghost.add_module("game", Module::new("world"));
}

#[test]
fn programs_that_use_a_host_are_checked_without_calling_it() {
    let mut checker = Checker::new();
    let wall = Class::<Wall>::new("Wall", "a wall");
    let wall = wall.made_by(1, |_| -> Result<Wall, _> { panic!("nothing is made") });
    let module = Module::new("scene")
        .function("draw", 1, |_| panic!("nothing is called"))
        .property("width", |_| panic!("nothing is read"))
        .class(wall);
    checker.add_module("game", module);
    let program = "import \"game:scene\";\n\
        import { Wall, Wal, draw } from \"game:scene\";\n\
        class Door extends Wall {}\n\
        const wall = new Wall(1);\n\
        wall.anything(scene.width);\n\
        scene.drow(wall); scene.height; draw();\n\
        new scene.Wall(2) is Wall;";
    checker.add_text("main.gs", program);
    let faults = checker.finish();
    let messages: Vec<&str> = faults.iter().map(|fault| fault.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "module `scene` does not define `Wal`",
            "module `scene` has no method `drow`",
            "module `scene` has no property `height`",
            "`scene.draw()` expects 1 argument, got 0",
        ]
    );
}

#[test]
fn classes_of_a_host_are_types() {
    let text = "let f = (ball: Ball): Wall? => ball.size > 1 ? ball : null;";
    let world = World::default();
    let mut ghost = world.interpreter();
    ghost.run("f.gs", &format!("{IMPORTS}{text}")).unwrap();
    let mut said = |call: &str| match ghost.evaluate("main.gs", call) {
        Ok(answer) => answer.unwrap_or("null".into()),
        Err(faults) => faults[0].to_string(),
    };
    assert_eq!(said("f(new Ball(1));"), "null");
    assert_eq!(
        said("f(world.wall());"),
        "type error: `f()` expects `ball` to be a `Ball`, got a wall"
    );
    assert_eq!(said("f(Ball);"), "type error: `f()` expects `ball` to be a `Ball`, got a class");
    assert_eq!(
        said("f(new Ball(2));"),
        "type error: this function has to give back a `Wall` or null, got a ball"
    );
    assert_eq!(said("let made = {}; made[Ball] = 3; made[Ball];"), "3");
    assert_eq!(said("import \"ghost:reflect\"; reflect.parameters(f)[0].types;"), "[class Ball]");
}

#[test]
fn a_host_gives_a_program_its_turns() {
    const FRAME: Duration = Duration::from_millis(10);
    let mut ghost = Interpreter::new(std::io::sink());
    let program = "import { wait } from \"ghost:timer\";
        import \"ghost:os\";
        const seen = [];
        function look() { return seen.toString(); }
        async function every(name, time) { while (true) { await wait(time); seen.push(name); } }
        async function once(name) { await wait(25); seen.push(name); return name; }
        async function fails() { await wait(5); null.size; }
        every(\"a\", 10);
        once(\"b\");
        os.sleep(30);";
    ghost.begin("main.gs", program).unwrap();
    let look = |ghost: &mut Interpreter| match ghost.call("look", &[]).unwrap() {
        Value::String(text) => text.replace("\"", ""),
        other => panic!("{other:?}"),
    };
    assert_eq!(look(&mut ghost), "[]");
    // However long the program takes to begin, and the host after that, only the time that
    // the host tells of counts.
    std::thread::sleep(Duration::from_millis(30));
    assert!(ghost.turn(Duration::ZERO).unwrap());
    assert_eq!(look(&mut ghost), "[]");
    assert!(ghost.turn(FRAME).unwrap());
    assert_eq!(look(&mut ghost), "[a]");
    // What happens in one long turn happens at its own time.
    assert!(ghost.turn(FRAME * 3).unwrap());
    assert_eq!(look(&mut ghost), "[a, a, b, a, a]");

    // A failure that nobody waits for is told once, and the rest goes on.
    ghost.call("fails", &[]).map(drop).unwrap();
    let faults = ghost.turn(FRAME).unwrap_err();
    assert_eq!(faults[0].message, "null has no property `size`");
    assert!(ghost.turn(FRAME).unwrap());

    // What a function will answer can be asked for later.
    let Value::Kept(promise) = ghost.call("once", &["c".into()]).unwrap() else { panic!() };
    assert_eq!(ghost.outcome(&promise), None);
    ghost.turn(FRAME * 3).unwrap();
    assert_eq!(ghost.outcome(&promise), Some(Ok("c".into())));
    let Value::Kept(promise) = ghost.call("fails", &[]).unwrap() else { panic!() };
    ghost.outcome(&promise);
    ghost.turn(FRAME).unwrap();
    let fault = ghost.outcome(&promise).unwrap().unwrap_err();
    assert_eq!(fault.message, "null has no property `size`");

    // A host can skip it, too.
    let Value::Kept(promise) = ghost.call("once", &["d".into()]).unwrap() else { panic!() };
    assert_eq!(ghost.stop(&promise), Ok(true));
    assert_eq!(ghost.stop(&promise), Ok(false));
    ghost.turn(FRAME * 3).unwrap();
    assert_eq!(ghost.outcome(&promise), Some(Ok(Value::Null)));
    assert!(!look(&mut ghost).contains('d'));

    // Another program begins without what the last one waited for.
    ghost.begin("main.gs", "let x = 1;").unwrap();
    assert!(!ghost.turn(FRAME).unwrap());
}

#[test]
fn promises_of_a_host() {
    let asked: Rc<RefCell<Vec<Kept>>> = Rc::default();
    let (doors, again) = (asked.clone(), asked.clone());
    let doors = Module::new("doors")
        .function("open", 0, move |call| {
            let promise = call.promise();
            doors.borrow_mut().push(promise.clone());
            Ok(promise.into())
        })
        .function("push", 1, move |call| {
            let outcome = call.value(0)?;
            let promise = again.borrow_mut().remove(0);
            Ok(call.settle(&promise, Ok(outcome))?.into())
        })
        .function("count", 1, |call| {
            let last = call.integer(0)?;
            Ok(call.work(
                move || (0..last).sum::<i64>(),
                |sum| match sum {
                    0 => Err(Fault::new(Kind::Value, "there is nothing to count").into()),
                    sum => Ok(sum.into()),
                },
            ))
        })
        .function("lost", 0, |call| Ok(call.work(|| panic!("on purpose"), |()| Ok(Value::Null))));
    let mut ghost = Interpreter::new(std::io::sink());
    ghost.add_module("game", doors);
    let program = "import \"game:doors\";
        let seen = null;
        async function enter() {
            try { seen = await doors.open(); } catch (error) { seen = error.message; }
        }
        enter();
        assert doors.push(\"creak\");
        assert await doors.count(5) == 10;
        const all = Promise.all([doors.count(3), doors.count(4)]);
        assert await all == [3, 6];
        try { await doors.count(0); } catch (error) { assert error.message == \"there is nothing to count\"; }
        assert seen == \"creak\";";
    ghost.run("main.gs", program).unwrap();
    let faults = ghost.run("main.gs", "import \"game:doors\"; await doors.lost();").unwrap_err();
    assert_eq!(faults[0].kind, Kind::Internal);

    // The host itself settles one, and does it once.
    ghost.begin("main.gs", program.split("assert").next().unwrap()).unwrap();
    let door = asked.borrow_mut().pop().unwrap();
    let locked = Fault::new(Kind::Value, "the door is locked");
    assert_eq!(ghost.settle(&door, Err(locked.into())), Ok(true));
    assert_eq!(ghost.settle(&door, Ok(1.into())), Ok(false));
    assert!(!ghost.turn(Duration::ZERO).unwrap());
    let seen = ghost.evaluate("prompt", "seen").unwrap();
    assert_eq!(seen.as_deref(), Some("the door is locked"));
    // Only a promise can be settled.
    let enter = ghost.function("enter").unwrap();
    assert!(ghost.settle(&enter, Ok(Value::Null)).is_err());
}

struct Vector(Vec<f64>);

struct Shade(f64);

/// What a vector does beside a number or another vector.
fn beside_a_vector(operator: BinaryOp, sides: [Value; 2]) -> Answer<Option<Value>> {
    let numbers = |side: &Value| match side {
        Value::Object(object) => object.get::<Vector>().map(|vector| vector.0.clone()),
        Value::Integer(number) => Some(vec![*number as f64]),
        Value::Decimal(number) => Some(vec![*number]),
        _ => None,
    };
    let [Some(a), Some(b)] = sides.each_ref().map(numbers) else { return Ok(None) };
    if a.len() != b.len() && a.len() != 1 && b.len() != 1 {
        let message = format!("a vector of {} can't stand beside one of {}", a.len(), b.len());
        return Err(Fault::new(Kind::Value, message).with_help("make them as long").into());
    }
    let work_out = match operator {
        BinaryOp::Add => |a, b| a + b,
        BinaryOp::Subtract => |a, b| a - b,
        BinaryOp::Multiply => |a, b| a * b,
        BinaryOp::Divide => |a, b| a / b,
        _ => return Ok(None),
    };
    let length = a.len().max(b.len());
    let numbers = (0..length).map(|at| work_out(a[at % a.len()], b[at % b.len()])).collect();
    Ok(Some(Value::object(Rc::new(Vector(numbers)))))
}

/// A module whose classes stand beside operators, and one that does not.
fn space() -> Module {
    let vector = Class::<Vector>::new("Vector", "a vector")
        .made_by(1.., |call| Ok(Vector(call.all_numbers()?)))
        .text(|vector| format!("{:?}", vector.0))
        .arithmetic(beside_a_vector)
        .negated(|vector| {
            let numbers = vector.0.iter().map(|number| -number).collect();
            Ok(Value::object(Rc::new(Vector(numbers))))
        });
    let shade = Class::<Shade>::new("Shade", "a shade")
        .made_by(1, |call| Ok(Shade(call.number(0)?)))
        .text(|shade| format!("Shade {}", shade.0))
        .arithmetic(|operator, [left, right]| {
            assert!(operator != BinaryOp::Remainder, "on purpose");
            // Only a vector can be darkened by one.
            let (Value::Object(vector), Value::Object(shade)) = (left, right) else {
                return Ok(None);
            };
            let (Some(vector), Some(shade)) = (vector.get::<Vector>(), shade.get::<Shade>()) else {
                return Ok(None);
            };
            if operator != BinaryOp::Multiply {
                return Ok(None);
            }
            Ok(Some(format!("{:?} in shade {}", vector.0, shade.0).into()))
        });
    let wall = Class::<Wall>::new("Wall", "a wall").made_by(0, |_| Ok(Wall));
    Module::new("space").class(vector).class(shade).class(wall)
}

/// What a program answers that has two vectors.
fn with_space(text: &str) -> String {
    let mut ghost = Interpreter::new(std::io::sink());
    ghost.add_module("app", space());
    let start = "import { Vector, Shade, Wall } from \"app:space\";
        let a = new Vector(1, 2); let b = new Vector(4, 5);";
    ghost.run("start", start).unwrap();
    match ghost.evaluate("main.gs", text) {
        Ok(answer) => answer.unwrap(),
        Err(faults) => match &faults[0].help {
            Some(help) => format!("{} | {help}", faults[0]),
            None => faults[0].to_string(),
        },
    }
}

#[test]
fn instances_stand_beside_operators() {
    for (text, want) in [
        ("a + b", "[5.0, 7.0]"),
        ("a - b", "[-3.0, -3.0]"),
        ("a * 2", "[2.0, 4.0]"),
        // Both sides come as they were written.
        ("2 / a", "[2.0, 1.0]"),
        ("a / 2", "[0.5, 1.0]"),
        ("-a", "[-1.0, -2.0]"),
        ("-(a + 1) * b", "[-8.0, -15.0]"),
        ("a += b; a", "[5.0, 7.0]"),
        ("let all = {sum: a}; all.sum *= 3; all.sum", "[3.0, 6.0]"),
        ("[a, b].map(x => x + 1)", "[[2.0, 3.0], [5.0, 6.0]]"),
        // Often enough that machine code is made of it.
        ("let sum = a; for (let i in 1..5000) { sum = sum + a - b * 0; } sum", "[5001.0, 10002.0]"),
        // The right side is asked when the left one has no answer.
        ("a * new Shade(3)", "[1.0, 2.0] in shade 3"),
        ("new Shade(3) * a", "type error: can't multiply a shade by a vector"),
        ("a + new Shade(3)", "type error: can't add a vector and a shade"),
        ("a % b", "type error: can't take the remainder of two vectors"),
        ("a + b % b", "type error: can't take the remainder of two vectors"),
        ("a / \"2\"", "type error: can't divide a vector by a string"),
        ("null - a", "type error: can't subtract a vector from null"),
        ("a + new Wall()", "type error: can't add a vector and a wall"),
        ("new Wall() + new Wall()", "type error: can't add two walls"),
        ("-new Wall()", "type error: can't negate a wall"),
        ("-new Shade(1)", "type error: can't negate a shade"),
        (
            "[a] + [b]",
            "value error: can't use `+` on these values: expected a number or a list of numbers, \
             found a vector",
        ),
        ("a + [1, 2]", "type error: can't add a vector and a list"),
        ("a < b", "type error: can't compare two vectors with `<`"),
        ("a == new Vector(1, 2)", "false"),
        (
            "a + new Vector(1, 2, 3)",
            "value error: a vector of 2 can't stand beside one of 3 | make them as long",
        ),
    ] {
        assert_eq!(with_space(text), want, "{text}");
    }
}

#[test]
fn an_operator_that_panics_does_not_take_the_program_with_it() {
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let answer = with_space("try { a % new Shade(1); } catch (e) { 1; }");
    std::panic::set_hook(quiet);
    let want = "internal error: `%` stopped unexpectedly | this is a bug in what runs your \
                program, not in the program itself";
    assert_eq!(answer, want);
}

#[test]
fn a_report_says_what_stood_beside_an_operator() {
    let mut ghost = Interpreter::new(std::io::sink());
    ghost.add_module("app", space());
    let text = "import { Vector } from \"app:space\";
let mix = new Vector(1, 2);
let seen = new Vector(1, 2, 3);
seen * mix;
";
    let fault = &ghost.run("main.gs", text).unwrap_err()[0];
    let report = ghost.render(fault, Profile::Plain);
    assert!(report.contains("`seen` is the vector [1.0, 2.0, 3.0]"), "{report}");
    assert!(report.contains("`mix` is the vector [1.0, 2.0]"), "{report}");
    assert!(report.contains("main.gs:4:6"), "{report}");
}

#[test]
fn an_editor_knows_what_arithmetic_makes() {
    let mut checker = Checker::for_editing();
    let class = Class::<Vector>::new("Vector", "a vector")
        .made_by(1, |_| -> Result<Vector, _> { panic!("nothing is made") })
        .property("length", |_, _| panic!("nothing is read"))
        .arithmetic(|_, _| panic!("nothing is worked out"))
        .negated(|_| panic!("nor this"));
    checker.add_module("app", Module::new("space").class(class));
    let start = "import { Vector } from \"app:space\";\nlet a = new Vector(1);\n";
    for asked in ["(a + 1).", "(2 * a).", "(-a).", "let b = -a * 2 - a; b."] {
        let text = format!("{start}{asked}");
        let known = checker.suggest("main.gs", &text, text.len());
        assert!(known.iter().any(|entry| entry.name == "length"), "{asked}");
    }
}
