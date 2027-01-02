# Embedding Ghost

A program written in Rust can run Ghost programs, call their functions, and give them
modules and classes of its own. [Lumen](https://github.com/ghost-language/lumen) does all of
that: it is a game engine whose games are written in Ghost.

```rust
use ghost_lang::Interpreter;

let mut ghost = Interpreter::new(std::io::stdout());
ghost.run("hello.gs", "console.log(\"hello\");").unwrap();
```

`run` takes a name for reports and the text of the program. What the program prints goes to
the writer. `set_reports` takes another one for `console.error()`, `console.warn()` and faults that don't
stop the program, which `ghost` itself gives standard error. `set_directory` says where its files and imports are, which is otherwise the
folder the host runs in.

## Calling a program

An interpreter keeps what a program declares, so its functions can be called afterwards, as
often as you like:

```rust
use ghost_lang::Interpreter;
use ghost_lang::host::Value;

let mut ghost = Interpreter::new(std::io::stdout());
ghost.run("game.gs", "
    let score = 0;
    function hit(points) { score += points; return score; }
").unwrap();

ghost.call("hit", &[Value::Integer(5)]).unwrap();
assert_eq!(ghost.call("hit", &[Value::Integer(2)]).unwrap(), Value::Integer(7));
assert!(!ghost.declares("miss"));
```

A `Value` is a copy of what the program has: `Null`, `Bool`, `Integer`, `Decimal`, `String`,
`Bytes`, `List` or `Map`. `into()` makes one from the Rust type. What can't be copied, such as a
function, comes as a `Kept`: Ghost holds on to it until you drop it, and `call_kept` calls it.

## Modules

```rust
use ghost_lang::Interpreter;
use ghost_lang::host::Module;

let screen = Module::new("screen")
    .function("area", 2, |call| {
        let [width, height] = call.numbers()?;
        Ok((width * height).into())
    })
    .function("mode", 1..=2, |call| {
        let mode = call.one_of(0, &["window", "full"])?;
        Ok((mode == 1).into())
    })
    .property("width", |_| Ok(800.into()));

let mut ghost = Interpreter::new(std::io::stdout());
ghost.add_module("app", screen);
ghost.run("main.gs", "
    import \"app:screen\";
    console.log(screen.area(screen.width, 2), screen.mode(\"full\"));
").unwrap();
```

The number after a function's name is how many arguments it takes: `2`, `1..=2`, or `1..` for
any number from one. The methods of `call` read an argument, and answer with a report in the
words Ghost uses everywhere if it is of the wrong kind. `ghost` is the one scheme that is
taken.

A property is worked out each time a program reads it. A program can't change one.

## Classes

An instance of a host's class is a Rust value. Any type will do:

```rust
use ghost_lang::Interpreter;
use ghost_lang::fault::Kind;
use ghost_lang::host::{Class, Module, Value};
use std::cell::Cell;

struct Ball {
    size: Cell<f64>,
}

let ball = Class::<Ball>::new("Ball", "a ball")
    .made_by(1, |call| {
        let size = call.number(0)?;
        if size <= 0.0 {
            return Err(call.fault_about(0, Kind::Value, "needs a size above zero").into());
        }
        Ok(Ball { size: Cell::new(size) })
    })
    .method("grow", 1, |ball, call| {
        ball.size.set(ball.size.get() + call.number(0)?);
        Ok(Value::Null)
    })
    .property("size", |ball, _| Ok(ball.size.get().into()))
    .text(|ball| format!("Ball of {}", ball.size.get()));

let mut ghost = Interpreter::new(std::io::stdout());
ghost.add_module("game", Module::new("world").class(ball));
ghost.run("main.gs", "
    import { Ball } from \"game:world\";

    let ball = new Ball(2);
    ball.grow(1);
    console.log(ball.size, `${ball}`);
").unwrap();
```

`"a ball"` is what reports call an instance: "expects argument 1 to be a ball". A class without
`made_by` can't be made with `new`, and its instances come from the host, as
`Value::object(rc)`. `call.object::<Ball>(0)` reads one that is an argument.

Methods get the instance as an `&Rc`, so what changes in it is in a `Cell` or `RefCell`. **Don't
hold a borrow while you call into Ghost**: the program may call the same method again.

The collector frees an instance some time after the program has lost it. One that holds a file
or something else that is scarce should have a method that lets go of it. If it holds much
memory, say how much with `weight`, so that the collector comes round sooner.

### Operators

A class whose instances are something like numbers, such as a vector or a length, can say what
`+`, `-`, `*`, `/` and `%` do with them:

```rust
use ghost_lang::Interpreter;
use ghost_lang::host::{Answer, BinaryOp, Class, Module, Value};
use std::rc::Rc;

struct Vector(f64, f64);

fn beside(operator: BinaryOp, [left, right]: [Value; 2]) -> Answer<Option<Value>> {
    // A number counts for both parts.
    let parts = |side: &Value| match side {
        Value::Object(object) => object.get::<Vector>().map(|vector| (vector.0, vector.1)),
        Value::Integer(number) => Some((*number as f64, *number as f64)),
        Value::Decimal(number) => Some((*number, *number)),
        _ => None,
    };
    let (Some(a), Some(b)) = (parts(&left), parts(&right)) else { return Ok(None) };
    Ok(match operator {
        BinaryOp::Add => Some(Value::object(Rc::new(Vector(a.0 + b.0, a.1 + b.1)))),
        BinaryOp::Multiply => Some(Value::object(Rc::new(Vector(a.0 * b.0, a.1 * b.1)))),
        _ => None,
    })
}

let vector = Class::<Vector>::new("Vector", "a vector")
    .made_by(2, |call| Ok(Vector(call.number(0)?, call.number(1)?)))
    .text(|vector| format!("({}, {})", vector.0, vector.1))
    .arithmetic(beside)
    .negated(|vector| Ok(Value::object(Rc::new(Vector(-vector.0, -vector.1)))));

let mut ghost = Interpreter::new(std::io::stdout());
ghost.add_module("game", Module::new("space").class(vector));
ghost.run("main.gs", "import { Vector } from \"game:space\";").unwrap();
let mut answer = |text: &str| ghost.evaluate("main.gs", text).map(Option::unwrap);
assert_eq!(answer("new Vector(1, 2) + new Vector(3, 4)").unwrap(), "(4, 6)");
assert_eq!(answer("2 * -new Vector(1, 2)").unwrap(), "(-2, -4)");
let faults = answer("new Vector(1, 2) / 2").unwrap_err();
assert_eq!(faults[0].message, "can't divide a vector by a number");
```

It is asked when an instance is on either side, and gets both in the order they were written, so
`2 / a` and `a / 2` can differ. `None` means that the class has no answer: Ghost then asks the
class on the right, if that is another one, and reports what can't be done if that has none
either. When the operator is right and the values aren't, such as two vectors that differ in length,
answer with a `Fault` of your own. The report shows both sides with it. `-a` is asked of `negated`,
and `a += b` is `a = a + b`.

**This is for arithmetic**, which is all that operators mean in Ghost. Joining two things or adding
something to a collection is a method. `==`, `<` and the others that compare can't be
changed, `a++` is for numbers only, and lists of instances can't be added item by item.

## What is written in Ghost

A program can't extend a class whose instances are Rust values. If it should, write the class in
Ghost and give it to the module. The program sees no difference:

```rust
use ghost_lang::Interpreter;
use ghost_lang::host::{Module, Value};

let code = r#"
    abstract class Actor {
        x = 0;
        begin() {}
    }

    const actors = [];

    // Makes an actor of a class in a file of the program.
    function place(name, values = {}) {
        const Kind = find(name);
        let actor = new Kind();
        for (let key, value in values) { set(actor, key, value); }
        actor.begin();
        actors.push(actor);

        return actor;
    }
"#;

let stage = Module::new("stage")
    .written(code, &["Actor", "place"])
    .inside("find", 1, |call| {
        let name = call.string(0)?.to_owned();
        call.import(&format!("actors/{}", name.to_lowercase()), &name)
    })
    .inside("set", 3, |call| {
        let Value::Kept(actor) = call.value(0)? else { return Err(call.refuse(0, "an actor")) };
        let (name, value) = (call.string(1)?.to_owned(), call.value(2)?);
        call.set(&actor, &name, value)?;
        Ok(Value::Null)
    });

let mut ghost = Interpreter::new(std::io::stdout());
ghost.add_module("app", stage);
ghost.run("main.gs", "
    import { Actor } from \"app:stage\";

    class Cat extends Actor { begin() { this.x += 1; } }
").unwrap();
assert_eq!(ghost.evaluate("main.gs", "new Cat().x").unwrap().unwrap(), "0");
```

`written` takes the code and the names in it that programs can import: functions, classes, and values such
as the one instance of a class. Everything else in there stays in there. `inside` adds a function that only
this code can call, for what has to be done in Rust. The code runs when a program first asks for
any of it. It can import other modules of the host and of Ghost, but no files. Reports never show it, and a mistake
in it is reported as an internal error.

Three methods of `call` are for a host that puts a program together from its files:

| Method | What it does |
|---|---|
| `import(path, name)` | What `import { name } from "path"` gives in the folder of the program. The file runs once, whoever imports it. |
| `set(instance, name, value)` | `instance.name = value`, as if it were written outside of the class: with its types and setters, and not for what is private. |
| `classes_of(instance)` | The class of an instance and those that it extends, each with its name. |

An instance and a class come as a `Value::Kept`, as everything does that can't be copied.

## When something fails

`run` and `call` answer with a `Fault`. It is data: what kind of failure it is, a message, where,
which calls were in flight, and what would help. `render` writes the report that `ghost` shows.

```rust
use ghost_lang::Interpreter;
use ghost_lang::color::Profile;

let mut ghost = Interpreter::new(std::io::stdout());
let faults = ghost.run("main.gs", "let total = 1 + nothing;").unwrap_err();
assert_eq!(faults[0].message, "there is no variable called `nothing`");
eprintln!("{}", ghost.render_all(&faults, Profile::Plain));
```

`Look::detect(&std::io::stderr())` instead of `Profile::Plain` gives what `ghost` would show
there: the drawn report in a terminal, as wide as it is, and plain text in a file.

A host with a window of its own can draw the report itself. `parts` answers what it says: the
sentence, the lines of code and what to point at in them, what the values were, the advice and
the calls.

```rust
use ghost_lang::Interpreter;

let mut ghost = Interpreter::new(std::io::stdout());
let faults = ghost.run("main.gs", "let size = \"3\";\nlet area = size * 2;").unwrap_err();
let parts = ghost.parts(&faults[0]);
let code = parts.code.unwrap();
assert_eq!((parts.badge.as_str(), code.line), ("TYPE ERROR", 2));

let mark = &code.marks[0];
let line = code.lines.iter().find(|line| line.number == mark.line).unwrap();
assert_eq!(line.between(mark.from, mark.to), "size");
assert_eq!(mark.label.as_ref().unwrap().what, "string");
```

A panic in a function of the host becomes a report of an internal error, and the interpreter can
be used again. `ghost.stopper()` answers something that another thread can stop a program with,
such as one that never ends. If a program calls `os.exit()`, `exit_status()` has the number.

## Waiting

`run` goes on until nothing of the program [waits](waiting.md) any more. A game can't wait
for that, because it has to draw. `begin` runs a program up to where it has to wait, and
`turn` tells it how much time has passed and lets it go on. Time stands still in between, so
a game that is paused pauses its program.

```rust
use ghost_lang::Interpreter;
use std::time::Duration;

let mut ghost = Interpreter::new(std::io::stdout());
let program = r#"
    import { wait } from "ghost:timer";
    let line = "";
    async function scene() {
        line = "Who is there?";
        await wait(1000);
        line = "Nobody.";
    }
    scene();
"#;
ghost.begin("scene.gs", program)?;
let frame = Duration::from_millis(16);
let mut frames = 1;
while ghost.turn(frame)? { frames += 1; }
assert_eq!(frames, 63);
assert_eq!(ghost.evaluate("scene.gs", "line")?.as_deref(), Some("Nobody."));
# Ok::<(), Vec<ghost_lang::fault::Fault>>(())
```

`turn` answers whether something will go on by itself. The functions of the program can be
called between turns as before.

A function of a module can answer a promise. For something that happens at some time, it
makes one with `call.promise()` and keeps it, and the host settles it later:

```rust
use ghost_lang::Interpreter;
use ghost_lang::host::{Kept, Module};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

let asked: Rc<RefCell<Vec<Kept>>> = Rc::default();
let waiting = asked.clone();
let keys = Module::new("keys").function("next", 0, move |call| {
    let promise = call.promise();
    waiting.borrow_mut().push(promise.clone());
    Ok(promise.into())
});

let mut ghost = Interpreter::new(std::io::stdout());
ghost.add_module("lumen", keys);
ghost.begin("main.gs", r#"
    import "lumen:keys";
    let pressed = null;
    pressed = await keys.next();
"#)?;

// Later, when a key is pressed.
for promise in asked.borrow_mut().drain(..) {
    ghost.settle(&promise, Ok("space".into())).unwrap();
}
ghost.turn(Duration::ZERO)?;
assert_eq!(ghost.evaluate("main.gs", "pressed")?.as_deref(), Some("space"));
# Ok::<(), Vec<ghost_lang::fault::Fault>>(())
```

Work that takes long goes to a thread with `call.work(job, finish)`. `job` runs there and can
use nothing of the program. `finish` makes a value of what it found out:

```rust
use ghost_lang::Interpreter;
use ghost_lang::host::Module;

let world = Module::new("world").function("load", 1, |call| {
    let size = call.integer(0)?;
    Ok(call.work(move || (0..size).sum::<i64>(), |sum| Ok(sum.into())))
});

let mut ghost = Interpreter::new(std::io::stdout());
ghost.add_module("lumen", world);
ghost.run("main.gs", "import \"lumen:world\";\nassert await world.load(10) == 45;")?;
# Ok::<(), Vec<ghost_lang::fault::Fault>>(())
```

When the program calls an `async` function for the host, as `call` does, the answer is a
`Kept` with a promise. `outcome` says what came of it, or `None` while that is not known. A host
that has no use for it drops it, and `turn` then answers what the function has failed with, if it
does. `stop` ends the function where it waits, as [`stop()`](waiting.md#stopping) does in a
program. A promise that the host has made itself may be stopped by the program, and `settle` then
answers false.

## Checking programs

`Checker` is what `ghost check` uses. Given the host's modules it knows about those too, and
calls nothing in them.

```rust
use ghost_lang::Checker;
use ghost_lang::host::{Module, Value};

let mut checker = Checker::new();
let window = Module::new("window").function("resize", 2, |_| Ok(Value::Null));
checker.add_module("lumen", window);
checker.add_text("main.gs", "import \"lumen:window\";\nwindow.resize(320);");
let faults = checker.finish();
assert_eq!(faults[0].message, "`window.resize()` expects 2 arguments, got 1");
```

`add_file` reads a file and all that it imports. What `lend_text` says of a file is taken instead
of what is on the disk, also when another file imports it, which is what an editor with unsaved
files needs. Files that import each other can be lent in any order. And `to_json` writes what `--json` answers.

## Helping somebody write

`Checker::for_editing` is for an editor. It reads programs that are only half written, and
answers what could be written at a byte of a file, what a name there means, which function a
call is of, and what a file declares:

```rust
use ghost_lang::Checker;

let text = "/// Who is played.\nclass Player { jump(high) {} }\nlet ada = new Player();\nada.";
let mut checker = Checker::for_editing();
let members = checker.suggest("main.gs", text, text.len());
assert_eq!(members[0].written, "jump(high)");

let meaning = checker.about("main.gs", text, text.find("Player").unwrap()).unwrap();
assert_eq!(meaning.about, "Who is played.");
assert_eq!(meaning.at.unwrap().0, "main.gs");
```

Unlike `ghost check` it guesses where no type is written. It follows a value to where it comes
from: a variable to what is put in it, a parameter to what the calls hand over, an element to
what is added to its list. If that leads to several things, it takes the one that has what the
program uses of it. What a function in Rust gives back is what its page says. Members that
something may not have are marked with `is_guess`, and where nothing is known these are all that
the program has. What needs an import first has it in `import`. Lend the files that are not saved
before each question: an answer forgets them.

## Writing pages about what a host adds

A function in Rust can't say what its arguments are called or what it does. A page of Markdown
can, and is there to be read as well. Its title is the module or the class, and what that has is
under headings, written as it would be declared:

```markdown
# game:window

The window that the game is in.

### `resize(width: number, height: number)`

Changes how large it is, in pixels.
```

```rust
use ghost_lang::Checker;
use ghost_lang::host::{Module, Value};
use ghost_lang::reference::Page;

let window = || Module::new("window").function("resize", 2, |_| Ok(Value::Null));
let text = "# game:window\n\nThe window that the game is in.\n\n### `resize(width: number, \
    height: number)`\n\nChanges how large it is, in pixels.\n";
let page = Page::read("window.md", text);

// An editor says what is on the page.
let mut checker = Checker::for_editing();
checker.add_page(&page);
checker.add_module("game", window());
let text = "import \"game:window\";\nwindow.resize(";
let (called, argument) = checker.call_at("main.gs", text, text.len()).unwrap();
assert_eq!(called.written, "resize(width: number, height: number)");
assert_eq!(called.about, "Changes how large it is, in pixels.");
assert_eq!(argument, 0);

// A test keeps the page true: it answers what is missing, or isn't there any more.
let mut checker = Checker::new();
checker.add_module("game", window());
assert_eq!(checker.untrue(&[page], "game"), Vec::<String>::new());
```

An argument that can be left out has its value there (`places: number = 0`) or a `?` after its
name, `new Promise()` is how one is made, and `static all()` belongs to the class itself. The
pages of Ghost are in `ghost_lang::reference::PAGES`, and `Page::examples` has the code on one, for
a test that runs it.

## Running tests

`test` runs a program with [tests](testing.md) and answers what came of each. The host's
modules and classes are there as in any other program.

```rust
use ghost_lang::Interpreter;
use ghost_lang::host::Module;

let mut ghost = Interpreter::new(std::io::stdout());
let window = Module::new("window").function("width", 0, |_| Ok(640.0.into()));
ghost.add_module("lumen", window);
let program = r#"
    import { test } from "ghost:test";
    import "lumen:window";
    test("the window is wide", () => { assert window.width() > 800; });
"#;
let found = ghost.test("window.test.gs", program, None);
let fault = found.tests[0].fault.as_ref().unwrap();
assert_eq!(fault.message, "`window.width()` is 640, which is not more than 800");
```

## Changing a program while it runs

`reload` gives a program another version of one of its files, and the program goes on from where
it is. That is how Lumen lets a game change while it is played.

```rust
use ghost_lang::Interpreter;
use ghost_lang::host::Value;

let mut ghost = Interpreter::new(std::io::stdout());
ghost.run("main.gs", "
    let score = 0;
    let points = 1;
    function hit() { score += points; return score; }
").unwrap();
ghost.call("hit", &[]).unwrap();

ghost.reload("main.gs", "
    let score = 0;
    let points = 10;
    function hit() { score += points; return score; }
").unwrap();
assert_eq!(ghost.call("hit", &[]).unwrap(), Value::Integer(11));
```

What was changed is run again, and everything else keeps what it has:

- **Functions and classes** do what the new ones say, wherever they are used: in lists, in other
  files, and in functions that the host keeps. An instance has the new methods, and stays an
  instance of its class.
- **A variable** begins again if what it is given is written differently now. In the example
  `points` is, and `score` is not. A `const` also follows the other constants that it is worked
  out from.
- **A field** is the same: one that is new or that begins with something else is set on the
  instances that are there already, and the others keep what they have. So do static fields, and
  the cases of an enum stay the ones they were.
- **Files that import** the one that changed get what it offers now, and so do the ones that
  import those.
- **Calls, loops and conditions** outside of any function are not run again, since they set
  things up when the program begins. The lines of those that are new are in the `later` of the
  answer. A module can say that one of its functions may be called again, with
  `.repeated("name")`, and then such calls are made anew.

A function that was made inside another one, and is kept somewhere, still does what it did until
it is made again. So does a call that waits for a promise, and a generator that has begun: they
end with the code they began with, and the next call has the new one.

A variable that is given what an `await` answers is waited for, and `reload` returns after that.
While the program itself still waits outside of its functions, it can't be changed: `reload`
then answers a fault that says so, and the host can try again once the program has got to its
end.

`reload` answers `None` if the program doesn't use that file. If the file has a mistake in it,
the answer has the faults and nothing has changed. A fault while something runs again stops
only that statement, and it is tried again the next time.

## Looking at what a program has

`variables` answers what a file declares outside of any function, with what each has now, and
`set_variable` changes one. A path leads into instances, lists and maps. `files` has the names
of the files.

```rust
use ghost_lang::Interpreter;

let mut ghost = Interpreter::new(std::io::stdout());
ghost.run("main.gs", "
    class Player { speed = 100; }
    let player = new Player();
").unwrap();

let parts = ghost.variables("main.gs", &["player"]);
assert_eq!((&*parts[0].name, &*parts[0].text), ("speed", "100"));
ghost.set_variable("main.gs", &["player", "speed"], 250.into()).unwrap();
assert_eq!(ghost.variables("main.gs", &["player"])[0].text, "250");

// Where the program says what it is at first, for a tool that wants to change that too.
assert_eq!(ghost.written("main.gs", &["player", "speed"]).unwrap().text, "100");
```

## Memory and threads

An interpreter belongs to one thread, and so does everything it hands out. Two interpreters
share nothing.

Memory is tidied in small steps while a program runs. A host with time to spare, such as a game
that waits for the next frame, can offer it with `collect_for(time)`.
