# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Build and Development Commands

```bash
make run        # Build and run Ghost REPL
make build      # Build for all platforms (mac/linux/windows)
make test       # Run all tests with colored output
go test -v ./evaluator/...  # Run tests for a specific package
```

## The move to Rust

Ghost is moving from Go to Rust. `RUST.md` is the plan, and its bug ledger lists
what Go gets wrong. `crates/ghost-lang` is the Rust implementation: so far the
scanner, parser, compiler, bytecode machine, error reports, colour, classes,
imports, the methods of values, every module, `try` and `catch`, and a collector.
Tags such as `<Row>…</Row>` and `<p>…</p>`, `let`, `const`, `;`, `export`, `try`, `async`, `yield`, `enum`, `x => …`, `?.`, `??`, `..<`, `...` and `[key]:` in a
map, defaults in patterns and most of what classes can do are only in Rust:
Go stays as it was, and the two no longer read the same programs.
`crates/ghost-cli` is the `ghost` command, its prompt and line editor.
`conformance/` holds the programs it is checked against, `benchmarks/` the ones it
is timed with. All of them, `examples/` and the documents are written for the Rust
implementation.

```bash
cargo build --release
cargo run --release -p ghost-conformance -- target/release/ghost
cargo test      # the Rust front end against every case, and its own tests
# after changing what holds values: a collector that never rests
cargo build --release -p ghost-cli --features ghost-lang/stress --target-dir target/stress
cargo run --release -p ghost-conformance -- target/stress/release/ghost
# after changing `unsafe` code
MIRIFLAGS="-Zmiri-disable-isolation -Zmiri-deterministic-floats" cargo +nightly miri test -p ghost-lang
```

A program goes from `scanner.rs` through `parser/` to a `tree.rs`, from there
through `compiler/` to `bytecode.rs`, and is run by `machine.rs`. `class.rs`
holds classes, traits and interfaces, and `machine/class.rs` makes them and decides
who may use which member. A `Site` is one place in a program that uses a name: it
remembers what it found for the last class it met, and only what the code there may
use. `text.rs` is what a string is made of. `heap.rs` is the memory values live in and its collector,
which works in small steps between instructions. Code that overwrites or removes
a value inside an object has to tell `Heap::lose`, and code in Rust that calls
back into the program keeps what it needs in `Machine::hold`.
`host.rs` is what programs in Rust use to add modules and classes and to call programs:
`docs/embedding.md` is its page, whose examples run as tests, and Lumen is its largest
user. `crates/ghost-lang/tests/host.rs` tests it.
`machine/reload.rs` is `Interpreter::reload`, which changes a program while it runs: it
goes through a file one statement at a time, runs what is written differently, and puts a
class or function in the place in memory where the old one was. Whatever keeps something it
found out about a class has to forget it in `renewed` (`heap.rs`), and `tests/reloading.rs`
needs a row for anything new that can be declared. What is set aside in the middle of a call
keeps the chunk it began with (`as_begun` in `machine/wait.rs`). `machine/inspect.rs` is how a tool sees
and changes variables, tested in `tests/inspecting.rs`.
`machine/import.rs` finds and runs the files a program
imports, and `machine/execute.rs` the text it gives to `ghost.execute()`.
Everything that is true of an operator, whoever applies it, is in `ops.rs`.
`convert.rs` is `ghost convert`, which turns programs from before 1.0 into ones
with `let` and `;`. The parser reads those in its `older` mode, and notes in `Notes`
what has to be added or taken out.
`format/mod.rs` is `ghost fmt`. It writes the tokens again, with what the parser put in
`Notes` about blocks and statements, and compares the result with the original before it
answers. Where a line ends is the author's. `format/imports.rs` sorts imports afterwards, and files only if
`only_declares` finds that it makes no difference. New syntax needs a look at `needs_space` and
a row in `tests/formatting.rs`; `docs/formatting.md` is the page. Run it on `examples/`
and `benchmarks/` after changing them.
`machine/check.rs` is `ghost check`, and `Checker` its door from outside. It has no rules
of its own: it compiles with `Findings` to get every fault and unknown name, makes the
classes at the top of a file from an outline without code, and puts what the program does
with values it is sure of to the functions that the machine asks, such as `check_read`,
`check_assigned` and `no_method`. A new rule for members or calls belongs in one of
those. `what_is_found_without_running_is_wrong` in `conformance/src/front_end.rs` holds
it to the suite: nothing may be reported in a program that runs, but for what is never used
(`machine/check/unused.rs`). `bindings.rs` says what
each name in a tree can stand for, for this and for `explain.rs`.
`conformance/cases/checking.cases` and `docs/checking.md` go with it.
`Checker::for_editing` answers an editor instead (`machine/check/asking.rs`): what could be
written at a place, what a name means, what a call takes, what a file declares. It reads trees
with `ExprKind::Missing` in them, and `machine/check/guess.rs` goes on where `resolve` is not
sure. Nothing `ghost check` reports may ever rest on a guess, so all of that is behind
`is_asking`. `tests/asking.rs` goes with it.

`docs/reference` has a page for each module and each kind of value, and `docs/tour.md` the whole
language on one. They are what an editor shows, and where it has from what a function in Rust is
called with and does: `machine/check/reference.rs` reads them and says how they are written.
`tests/reference.rs` fails when something in the library has no entry, when an entry is of
something that isn't there, and when an example doesn't do what it says. So a new function needs
its entry there, and a new page its line in `PAGES`. What `ghost:terminal` has that is written in
Ghost is a `Member::Part`, and each class among it has a page, as `App` does.

`assert` is a statement: `Compiler::assertion` takes the condition apart, and `Op::Unmet`
and `Op::Untrue` make the fault when a part does not hold. `difference.rs` finds where two
values differ, and `explain.rs` puts names to it. `ghost:test` is `library/test.rs`,
`Interpreter::test` runs a program and answers a `Tested`, and `ghost-cli/src/test.rs` is
`ghost test`. `conformance/cases/asserting.cases`, `testing.cases` and `docs/testing.md` go
with these.

In a class, `private`, `static`, `readonly`, `get`, `set`, `abstract`, `interface`,
`implements` and `is` are names that the parser takes for words only where they can
be one (`Symbol::PRIVATE` and so on in `names.rs`). An instance has the fields its
class declares and no others. SPEC §8.8 has every rule, `conformance/cases/class-rules.cases`
a case for each, and `docs/classes.md` is the page for the documentation site.

`Error` is a class written in Ghost (`library/error.gs`), and what its instances know is
in `library/error.rs`. A `try` is a `Handler` in the chunk, which `Machine::unwind` looks
for once something has failed. Code in Rust that calls back into the program has to
leave everything right when that call fails, because the program may go on. A fault
that nothing may catch is made with `finally()`. SPEC §8.11 has the rules, and
`conformance/cases/catching.cases` and `docs/errors.md` go with it.

A `?.` is an `ExprKind::Maybe` in the chain it is in, and the whole chain an
`ExprKind::Chain`: a null jumps to where the chain ends. `=>` makes the same
`Function` as the keyword. `conformance/cases/short-forms.cases` and
`docs/short-forms.md` go with these.

A pattern is a `Target`. After `let`, in a parameter and in a loop it is read by
`Parser::pattern`; on the left of a bare `=` it is read as a literal first
(`Parser::target`). A parameter that is taken apart is called `Symbol::ARGUMENT`, which
no report and no program may ever see. An enum is a class with `Sort::Enum`, whose
cases `make_cases` puts in readonly static members. `conformance/cases/patterns.cases`,
`enums.cases` and `docs/enums.md` go with these.

A tag is an `ExprKind::Call` with `is_tag`, read by `parser/tag.rs`: one map with the attributes and, as
`children`, an `ExprKind::Children`, whose `runs` say how many parts touch each other. The scanner alone
decides whether a `<` begins one, as `format.rs` and `highlight.rs` read tokens without a parser. `Op::Tag`
stands before the call and `machine/tag.rs` has what it checks, once for each chunk a tag meets: a
function that takes its parameter apart (`Chunk::takes`) refuses what it doesn't take. A pattern has a
`rest`. `conformance/cases/tags.cases`, `docs/tags.md` and SPEC §8.13 go with these.

A tag with a small letter is an element of HTML: `ExprKind::Element` in the place of what is called.
`compiler/element.rs` makes one `Op::Page` of an element and those in it, with all that never changes as text, and
`machine/html.rs` writes the values in between. `html.rs` knows the elements, the attributes and how a value is escaped in
each place; nothing else may put text into a page. `Value::Html` is what comes out. `conformance/cases/html.cases` and
`docs/html.md` go with this.

`ghost:http` is `library/http.rs` and the folder beside it. `http.gs` has the classes, the middleware and what becomes of
a fault. `routes.rs` finds a route, `message.rs` reads what others send, `server.rs` has a thread for each connection,
`files.rs` sends files, and `client.rs` is `fetch()`, with `rustls` behind the feature `https`. A request comes as an
`Arrival::Request` in `machine/wait.rs`, which hands it to `serve()` in `http.gs`, and `send()` gives the answer back.
Whatever reads bytes of others has a test with damaged ones (`message::tests::damage`). `simulate()` tries routes without a
network. `conformance/cases/serving.cases`, `docs/web.md`, SPEC §9.11 and `examples/web` go with it.

`ghost:process` is `library/process.rs`, `process/running.rs` with the threads that read and write, and `process.gs`. A
program with `terminal` gets it through `without_terminal` in `terminal/live.rs`. Its cases start `ghost` itself, which
the suite puts first in `PATH`. `conformance/cases/processes.cases`, `docs/process.md` and SPEC §9.11 go with it.

`commands.rs` reads what a program is given where it is started, and writes the page of help and the mistakes. `ghost`
uses it in `ghost-cli/src/options.rs`, and programs through `Command`, which is `library/terminal/commands.rs` and
`commands.gs`. `conformance/cases/commands.cases`, `command-line.cases` and `docs/commands.md` go with it. What goes to
standard error is written by `Machine::complain`.

A type is a `Type` in the tree and a `TypePlan` in the chunk of the function it is in: a set
of `Kinds` and the classes it names. `Op::Expect` and `Op::ExpectType` check it, and
`Op::ReturnKind` and `Op::ReturnType` do so while they return. `machine/types.rs` has the
checks and their reports, `machine/check/types.rs` what `ghost check` makes of types, and
`library/reflect.rs` is `ghost:reflect`. What a type costs is counted, so measure after
changing these. `conformance/cases/types.cases`, `reflect.cases` and `docs/types.md` go with
them.

`machine/wait.rs` has all that waits: `Promise`, `Paused` (the registers of an `async` function
that waits, and of the calls it is in) and `Generator`. What programs see are the classes in
`library/promise.gs` and `generator.gs`, whose first field holds the real one. `Op::Begin` makes
the promise of a call, `Op::Await` answers at once or sets the call aside, and `Op::Settle` ends
it. `Waits` has what can go on, the timers and the jobs of threads, and only `go_through` lets
anything go on. `Machine::stop` is `promise.stop()`: what a promise `needs` says what ends with
it, so whatever makes a promise that something works for says so with `need`. Code in Rust that calls a function waits for its answer with `wait_here`, or says
that nobody does with `drop_answer`. `Interpreter::begin` and `turn` are for hosts with frames.
SPEC §8.12 has the rules, and `conformance/cases/waiting.cases`, `stopping.cases`, `yielding.cases`,
`docs/waiting.md` and `docs/generators.md` go with it.

`Set`, `Bytes` and `Pattern` are `Value`s of their own, whose classes are the `Maker`s in
`library/set.rs`, `bytes.rs` and `pattern.rs`: `HostClass::of_library`, with an `Own` that says
which. A set is a `Map` with keys only. What other languages call a method is in `known_as`
(`library/mod.rs`), for "did you mean". `conformance/cases/sets.cases`, `bytes.cases` and
`patterns-of-text.cases` go with them. `formats.cases` goes with `base64`, `hex`, `url`, `csv` and
`toml`. A map of options, wherever a function takes one, is read by `library/options.rs`.

`ghost:terminal` is `library/terminal.rs` and the folder beside it. Everything it draws is a
string: `styled.rs` reads one into lines of `Glyph`s, each with its `Style` and width, and
writes them again, and no other code may measure text or put it together. `Style`, `Color` and
`Palette` are in `color.rs`. `tests/terminal.rs` has what it draws in colour,
`conformance/cases/terminal.cases` and `docs/terminal.md` the rest. `examples/terminal` has the
examples of Lip Gloss and Bubble Tea in Ghost, and `ghost-cli/tests/apps.rs` runs all of them.
`look.rs` is `style()`, `<Text>` and `<Box>`: they read a `Look`, which is only letters or a whole block.
In a tag of this module a child that is a list stands on one line (`Machine::children`).
Apps, their parts and questions are Ghost code, `app.gs`, `parts.gs` and `questions.gs`, which is only
loaded once a program asks for it. They are one file to the compiler, which stops with an internal
error if anything is wrong in it: `ghost check` on the three put together says what. A part that moves
calls `later()` in its `view()`. `live.rs` has what it stands on: `Live` is the terminal while a program has it, and
`Machine::close_terminal` gives it back, which has to happen before anything else is printed.
`crates/ghost-cli/tests/apps.rs` plays them on a real terminal, and `conformance/cases/apps.cases`,
`parts.cases`, `docs/apps.md` and `docs/parts.md` go with them. Look at `examples/gloss.gs` and
`examples/gallery.gs` after changing any of it.

Only `false` and `null` count as false. `and` and `or` take any value and answer a
boolean, and `Parser::check_sides` reports `name or "nobody"`.

A statement ends with `;`, `let` and `const` make variables, and `=` only changes
one that exists. New reports go through `Fault`, one for each mistake.

Reports: a `Fault` says what kind of failure it is, in a sentence, and where. Code
that fails because of a value adds `about(part, value)`, which is all the machine
does. `explain.rs` later reads the source again and works out what the value was
called, where it came from and what would fix it. `render/parts.rs` puts that together
as `Parts`, which `render/drawn.rs` draws for a terminal and Lumen in its window, so
what a report says is only decided there. `render/plain.rs` writes it for a file or a
pipe, which is what `conformance/` compares. Messages start lower-case, say "can't", name values with
their article ("a number") and quote code in backticks. All colour is a `Role` in
`color.rs`.

## Architecture Overview

The Go implementation is a tree-walking interpreter. The execution pipeline follows this flow:

**Source Code → Scanner → Parser → AST → Evaluator → Object**

### Core Packages

- **scanner/** - Lexical analysis. Transforms source into tokens. Keywords defined in `scanner/scanner.go:21-48`.
- **token/** - Token type definitions and the Token struct containing lexeme, literal, position info.
- **parser/** - Recursive descent parser using Pratt parsing. Each AST node type has its own parsing function (e.g., `parser/function.go`, `parser/if.go`).
- **ast/** - Abstract syntax tree node definitions. Base interfaces in `ast/ast.go`: `Node`, `StatementNode`, `ExpressionNode`.
- **evaluator/** - Tree-walking evaluation. Main entry point is `Evaluate()` in `evaluator/evaluator.go:15`. Each AST node type has a corresponding `evaluate*` function.
- **object/** - Runtime value types (Number, String, Boolean, List, Map, Function, Class, etc.). The `Object` interface requires `Type()`, `String()`, and `Method()`.
- **ghost/** - Main Ghost struct that orchestrates the pipeline (`ghost/ghost.go`). Entry point for embedding Ghost in Go applications, and the one place failures are printed.
- **fault/** - Structured diagnostics: what kind of failure, where, how wide, what would fix it, and which calls were in flight. One renderer produces every message Ghost prints.
- **source/** - A registry of scanned source text, so a failure can quote the line it happened on long after parsing finished.
- **color/** - Terminal styling by role rather than by escape code, and the rules for when styling is appropriate at all.

### Key Design Patterns

- **Scope**: Wraps Environment and tracks `Self` for method calls (`object/scope.go`).
- **Environment**: Variable storage with parent chain for lexical scoping (`object/environment.go`).
- **Library system**: Native functions and modules registered via `library.RegisterFunction()` and `library.RegisterModule()`. Built-in modules in `library/modules/`. Argument reading and validation goes through the shared helpers in `library/modules/args.go` (`arity`, `numberAt`, `listAt`, `gatherNumbers`, ...), which wrap the checks in `object/arguments.go` so that argument errors read the same across every module and every method on a value.
- **Broadcasting**: `object.Broadcast()` (`object/broadcast.go`) applies an operation elementwise across operands using numpy's rules — shapes line up from the right, and an axis of length one (or a missing axis) repeats. It lives in `object` because two callers must agree on it exactly: `evaluateListInfix` (`evaluator/list_infix.go`) for `+ - * / %` on lists, and the math module's `broadcast()` for its methods. `a + b` and `math.add(a, b)` are one operation reached two ways — never give either its own rules.
- **Errors**: see "Error handling" below. Nothing builds an error message by hand, and nothing below `ghost.Execute` prints one.
- **Math module**: split into a scalar layer (`math.go`), reductions (`math_statistics.go`), and arrays and linear algebra (`math_array.go`). Elementwise operations are written against plain numbers and registered with `registerElementwise`, which lifts them through `broadcast()`; reductions are registered with `registerReduction`, which flattens whatever it is given first. Adding a new elementwise method should be a one-line table entry, not a new set of type assertions.

### Object Method System

All object types implement the `Method(method string, tok token.Token, args []Object) (Object, bool)` interface. Methods are defined directly on object types (e.g., string methods in `object/string.go`). The token is the method's own name in the source: it is what lets a method report a bad argument at the call that made it, rather than asserting types inline and taking the interpreter down.

## Language Features

Ghost supports: classes with inheritance (`extends`), traits (`trait`/`use`), first-class functions, closures, lists, maps, for/for-in/while loops, switch statements, imports, compound operators (`+=`, `++`, etc.), and backtick template literals with `${}` interpolation.

### List operators

Arithmetic operators on lists are elementwise and broadcast (`[1, 2] * 2`, `[[1, 2], [3, 4]] + [10, 20]`). `==` and `!=` compare contents to any depth. Joining two lists is `concat()`, a method, because the operators are arithmetic — do not reintroduce `+` as concatenation. Ordering (`<`, `>`) between lists is deliberately unsupported: neither an elementwise nor a lexicographic reading is obviously right.

### Template literals

Backtick strings interpolate with `${expr}`, JS-style: `` `count: ${count}` ``. Each interpolated value is converted with the same `String()` representation every other native stringification point already uses (`console.log`, `print`, `string.format`), so no type needs an explicit `toString()` call to appear in a template. This is deliberately kept separate from `+`: plain string concatenation between mismatched types (`"count: " + count`) stays a type error, because operators keep one meaning — a template literal is the fluent way to build a mixed-type string, not a loosening of `+`.

The scanner does the work: a template is scanned as alternating chunk and expression tokens (`TEMPLATESTRING`/`TEMPLATESTRINGEND` for text, ordinary tokens for each `${...}`), tracked through a brace-depth stack (`Scanner.templateDepth`) so a `}` from a nested map literal or block doesn't close the interpolation early, and nesting (`` `${ `${x}` }` ``) falls out of the same stack. `parser.templateLiteral()` assembles the chunks and parsed expressions into `ast.TemplateString`; `evaluateTemplateString` stitches the result together at runtime.

### Class syntax

Classes follow JavaScript/TypeScript conventions. Methods are declared by name
with no `function` keyword, instances are built with `new`, and `super`
resolves members on the superclass of the class that declared the running
method. `super(...)` in a constructor calls the parent's, and is short for
`super.constructor(...)`; it is only in Rust.

```ghost
trait Loud {
    shout() { return this.speak().toUpperCase(); }
}

class Animal {
    legs = 4; // per-instance field

    constructor(name) {
        this.name = name;
    }

    speak() { return "..."; }
}

class Dog extends Animal {
    use Loud;

    constructor(name) {
        super(name);
    }

    speak() { return super.speak() + " woof"; }
}

new Dog("Fido").shout();
```

Field declarations in a class or trait body are initializers, not shared class
state: they are re-evaluated for each instance, ancestors first, before the
constructor runs. A method is a *member*, not a name in scope: a method body —
and a field initializer — resolves through the scope the class was declared in,
so a sibling method is reached as `this.method()` and a method never shadows an
import of the same name (§14 decision 12).

## Error handling

This section is about the Go implementation. *The move to Rust* above says what is
different there.

Every failure in Ghost is a `*fault.Fault`: a `Kind`, a sentence, a position with
a width, an optional suggested fix, and the calls that were in flight. Nothing
formats `"%d:%d: ..."` into a string by hand — the renderer in `fault/render.go`
turns a fault into the report below, and it is the only code that decides how a
message looks.

```
type error: cannot use `+` between number and string
 --> example.gs:4:15
  |
4 | total = count + label
  |               ^
  |
  = in sum(), called at example.gs:9:1
  = help: both sides of `+` have to be the same type
```

### Rules

- **Errors never reach Go.** A Ghost program cannot produce a Go panic, a Go
  traceback, or a silent wrong answer. Library methods read their arguments
  through the shared helpers rather than asserting types inline; the evaluator
  counts call depth so a runaway recursion is reported instead of overflowing
  the Go stack; and `ghost.Execute` recovers anything that still escapes and
  reports it as an internal error asking to be filed as a bug.
- **One vocabulary.** `object.Arity`, `object.NumberArgument`, and the rest of
  `object/arguments.go` are the only place an argument problem is worded.
  `library/modules/args.go` wraps them rather than restating them, so a method
  on a string and a method on `math` describe a bad argument identically. Type
  names in messages are the names `type()` answers with.
- **Kinds, not "runtime error".** Pick the `fault.Kind` that says what sort of
  mistake it is: `Syntax`, `Name`, `Type`, `Argument`, `Index`, `Value`,
  `Property`, `Import`, `System`, `Internal`. A failure that fits none of them
  is usually a message that has not been thought through yet.
- **Messages describe, they do not locate.** Write `` "`%s` is not defined" ``,
  not `"%d:%d: runtime error: unknown identifier: %s"`. The position comes from
  the token passed to `object.NewError(kind, tok, ...)`, and the report prints
  it. Messages start lower-case, end without a full stop, and quote code in
  backticks.
- **Help is for what to do next**, not for a second sentence of explanation.
  Where the interpreter is holding the answer — the names in scope, the methods
  a class has — offer it: `evaluator/errors.go` suggests the nearest name for a
  typo.
- **Color is a role, never an escape code.** Ask `color.Detect(writer)` for a
  profile and call `profile.Error(...)`, `profile.Help(...)`, and so on. A
  report rendered plain is the same text minus the paint.

  Detection answers Colored only on positive evidence, because escapes printed
  somewhere that cannot render them are worse than no colour at all. It honours
  `NO_COLOR`, `TERM=dumb`, `FORCE_COLOR`, `CLICOLOR_FORCE`, and `CLICOLOR=0`;
  beyond that the destination has to be a real terminal — an ioctl on Unix, a
  console handle on Windows, not the character-device guess that also matches
  `/dev/null` — and that terminal has to be able to render ANSI, which on Unix
  means a usable `TERM` and on Windows means successfully turning virtual
  terminal processing on. The per-platform half lives in `color/terminal_*.go`.
- **Only the top prints.** The scanner and parser collect faults; the evaluator
  returns error objects; `ghost.Execute` renders them. A `log.Error` inside the
  pipeline is a bug.

### Positions

Tokens carry `Line`, `Column`, and `Length`, all measured from where the lexeme
starts, so a caret underlines the whole of what went wrong. Errors are reported
at the thing that failed rather than at the punctuation next to it: a bad call
points at the callee's name, a bad method at the method's name.

## Version

Releases are the Rust implementation. Update the version in `Cargo.toml` when releasing;
README's *Releasing* has the rest. `.github/workflows/release.yml` builds and tries the
archives, only for macOS until 1.0.
`version/version.go` is that of the Go implementation, which gets no more releases.

## Working through SPEC.md §11–15 (the 1.0 gap list)

`SPEC.md` §12 (functionality to add) and §13 (defects to fix) are the punch
list for a stable 1.0; §14 records product-direction decisions the list
raises, and §15 ranks the open §13.13–§13.24 findings against each other. Sessions pick this work up incrementally, one item at a time, so the
following are standing rules rather than one-off notes:

- **One callout per session, start to finish.** Implement it, test it, and
  update `SPEC.md` before ending the session — don't leave an item
  half-done or the spec stale relative to the code. Mark the finished
  callout in §12/§13 (e.g. "— done." with a pointer to where it landed and
  where it's tested) rather than deleting it, so the document stays a
  record of what happened, not just what's left. Add newly-implemented
  methods/behavior to the relevant reference table in §8/§9 too — that
  table is what §12/§13 point back to.
- **Match existing naming before inventing new names.** When a gap item
  overlaps a method another type already has (e.g. `string` gaining what
  `list` already calls `contains`/`slice`), reuse that exact name rather
  than a same-meaning synonym — one vocabulary for one operation, the same
  principle §"Error handling" already applies to error wording.
- **A gap item that lists two spellings for one behavior isn't asking for
  both.** Where §12 writes `contains`/`includes` or `charAt`/`at` or
  `slice`/`substring`, that's flagging that *some* name for the operation is
  missing, not requesting synonym methods. Pick one (matching an existing
  convention if there is one) and write down which was picked and why —
  don't add both spellings "to be safe." Genuinely different operations
  written the same way (`indexOf`/`lastIndexOf`, `padStart`/`padEnd`) are
  not this case — implement both.
- **Follow the position-vs-range bounds rule from §13.6.** A method that
  reads *a position* (`charAt`, list/map/string indexing) is lenient —
  return `null`/`""` out of range, never an error. A method that reads *a
  range* (`slice`) validates both ends and raises an `Index` error out of
  range, matching `list.slice()`. Don't mix the two conventions on a new
  method without a documented reason.
- **String/list methods operate on runes, not bytes**, matching
  `string.length()`'s existing `utf8.RuneCountInString`. A new
  position/range-taking method converts to `[]rune` (or converts a byte
  offset back to a rune count, as `indexOf`/`lastIndexOf` do) rather than
  indexing `str.Value` directly — otherwise it silently disagrees with
  `length()` on what a "character" is for any non-ASCII input.
- **Route every new argument check through `object/arguments.go`'s
  helpers** (`Arity`, `ArityRange`, `NumberArgument`, `StringArgument`, ...)
  — never assert a type inline. This is what keeps a new method's error
  messages reading identically to every existing one.
- **Tests live next to the type they cover**, following
  `evaluator/list_methods_test.go` / `evaluator/map_methods_test.go`:
  one `evaluator/<type>_methods_test.go`, using the `evaluate()` /
  `isStringObject`/`isNumberObject`/`isBooleanObject`/`isErrorObject`
  helpers already in `evaluator/evaluator_test.go`, with a table per return
  type and one `Test<Type>MethodErrors` table for argument-error wording
  (assert the *exact* rendered message, position included).
- **Before ending a session on this list**, run `go build ./...` and
  `go test ./...` clean, then leave the next session a clear entry point —
  the next unclaimed item in §12/§13, in the order those sections already
  list them (§12: roughly descending likelihood of being hit by an ordinary
  user; §13: roughly descending damage) unless the user asks for a specific
  item instead. For §13.13–§13.24 — the findings from building Chisel and
  Studio on Ghost — take the highest open row of §15's priority table
  instead; those callouts are numbered in the order they were reported, not
  the order they should be fixed in.
