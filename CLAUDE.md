# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Ghost is a scripting language written in Rust. `crates/ghost-lang` is the language as a
library, `crates/ghost-cli` the `ghost` command with its prompt and line editor,
`conformance/` the programs it is held to, and `benchmarks/` the ones it is timed with.
`SPEC.md` says what everything does, `docs/` teaches it, and `RUST.md` has the reasons: how
Ghost moved from Go to Rust, its decisions (D1 and on), and the bugs that must not come back.

## Commands

```bash
make            # build and start the prompt
make test       # the tests of the crates, and the suite
make check      # formatting, clippy, tests, and the suite with a collector that never rests
make suite-all  # the suite without machine code, and with machine code of everything

cargo test      # the front end against every case, and the crates' own tests
cargo run --release -p ghost-conformance -- target/release/ghost [file/case] [--bless]
# after changing `unsafe` code
MIRIFLAGS="-Zmiri-disable-isolation -Zmiri-deterministic-floats" cargo +nightly miri test -p ghost-lang
```

After changing what holds values, run `make stress`: it shows what is freed too early.

## What a change needs

- **Cases** in `conformance/cases/`, one for each rule, with the exact text of a new report.
- **`SPEC.md`**, if what Ghost does changes, and the page in `docs/` that teaches it.
- **An entry in `docs/reference`** for a new function or member. A test compares both.
- **`ghost fmt` and `ghost check` on `examples/`** after changing either, or the syntax.
- **Nothing that breaks a program of 1.0.** Names and behaviour stay through `1.x` (`SPEC.md` §3).

## What Ghost is like

- **One name for one operation, everywhere.** Before a new name, look whether another type has the
  operation (`contains`, `slice`), and use that. No synonyms: what other languages call it goes into `known_as`, for the
  help of a report. `SPEC.md` §7 has the rules for names.
- **A place outside is `null`, a range outside is a fault** (`SPEC.md` §9).
- **Texts are counted in characters**, never in bytes.
- **Operators keep one meaning.** On lists they are arithmetic, item by item: joining is `concat()`. `+` never turns a
  number into text: that is what templates are for. Comparing two types is an error.
- **No program takes the host down**, and no failure goes by without a word.
- **`README.md`, `SPEC.md`, docs and comments are in plain words** and short sentences.

## How it is built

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
user. `crates/ghost-lang/tests/host.rs` tests it. What a host has written in Ghost (`Module::written`) is a
`Member::Part` as the library's own is, but it is loaded from a `Written` in `Host`.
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

`machine/code.rs` and its folder make machine code of what runs often, with Cranelift: `seen.rs` notes which kinds of
values came by, `make.rs` and `make/steps.rs` plan the code, `worker.rs` compiles it on a thread, and `help.rs` is what it
calls in Rust. It never decides anything of its own: where a value is not what was expected, it leaves to the interpreter,
which has every rule and every report. So a new instruction needs nothing there to work, only to be fast. What
changes how an object, a frame or a value lies in memory needs a look at `Places`. `code/none.rs` stands in where there is
none. `GHOST_MACHINE_CODE=off` and `eager` say when it is made, and in a build with debug assertions `GHOST_TELL_WHY=1` tells
what is made and why it is left. `tests/machine_code.rs` goes with it, and *Machine code* in `RUST.md` has the reasons.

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
Answers in pieces are in `streams.gs`, which is one file with `http.gs`, and `streams.rs`: a `Source` makes one, a `Reader`
reads one, and `flow.rs` is what stands between a thread that brings bytes and a program that wants lines or events.
A `Ticket` settles a promise from another thread. `gzip.rs` packs and unpacks, and `body.rs` reads what a server sends.
Web sockets are `sockets.gs`, a part of the same file, `sockets.rs` with what it calls and `socket.rs` with the protocol and its
two threads. `wire.rs` is a connection, secret or not, that one thread reads while another writes, and
`certificate.rs` what a server needs for a secret one, which `ghost-cli/tests/https.rs` tests.
Whatever reads bytes of others has a test with damaged ones (`message::tests::damage`). `simulate()` tries routes without a
network. `conformance/cases/serving.cases`, `streaming.cases`, `sockets.cases`, `docs/web.md`, SPEC §9.11, `examples/web`,
`examples/live` and `examples/board` go with it.

`ghost:process` is `library/process.rs`, `process/running.rs` with the threads that read and write, and `process.gs`. A
program with `terminal` gets it through `without_terminal` in `terminal/live.rs`. Its cases start `ghost` itself, which
the suite puts first in `PATH`. `conformance/cases/processes.cases`, `docs/process.md` and SPEC §9.11 go with it.

`commands.rs` reads what a program is given where it is started, and writes the page of help and the mistakes. `ghost`
uses it in `ghost-cli/src/options.rs`, and programs through `Command`, which is `library/terminal/commands.rs` and
`commands.gs`. `conformance/cases/commands.cases`, `command-line.cases` and `docs/commands.md` go with it. What goes to
standard error is written by `Machine::complain`.

A type is a `Type` in the tree and a `TypePlan` in the chunk of the function it is in: a set
of `Kinds` and the classes it names. `Op::Expect` and `Op::ExpectType` check it, and
`Op::ReturnKind` and `Op::ReturnType` do so while they return. A variable is checked by `Op::ExpectHere` before
it is assigned, unless `is_sure` in `compiler/types.rs` says that it fits. What a type says about the inside of a value,
or which value it is, is a `Shape` of its plan, and `Look` goes through values with them. `type` makes a `Body` with
`Sort::Type`, whose plan is the first in a function that is never called. `machine/types.rs` has the
checks and their reports, `machine/check/types.rs` what `ghost check` makes of types, and
`library/reflect.rs` is `ghost:reflect`. What a type costs is counted, so measure after
changing these. `conformance/cases/types.cases`, `typed-variables.cases`, `named-types.cases`,
`types-with-parts.cases`, `reflect.cases` and `docs/types.md` go with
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

`Matrix` comes from `ghost:math` and is a `Value` too (`Own::Matrix`), whose class is a `Member::Class` of the module. `matrix.rs`
has its numbers in either form and the arithmetic, by the rules of `broadcast.rs`; `library/matrix.rs` has its methods, and
`properties_of` in `library/mod.rs` what is read without a call. A function in `library/math` that goes through `each` takes one by
itself. One that reads whole lists has to ask `form_of`, and answer one if there is a form. `math/product.rs` says itself which
registers it uses: the results are the same to the last bit with each of them, so nothing there may multiply and add in one step.
`conformance/cases/matrices.cases` and `docs/matrices.md` go with it.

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

## Reports

A `Fault` says what kind of failure it is, in a sentence, and where. Code
that fails because of a value adds `about(part, value)`, which is all the machine
does. `explain.rs` later reads the source again and works out what the value was
called, where it came from and what would fix it. `render/parts.rs` puts that together
as `Parts`, which `render/drawn.rs` draws for a terminal and Lumen in its window, so
what a report says is only decided there. `render/plain.rs` writes it for a file or a
pipe, which is what `conformance/` compares. Messages start lower-case, say "can't", name values with
their article ("a number") and quote code in backticks. All colour is a `Role` in
`color.rs`.

The help of a report is for what to do next, not for a second sentence of explanation. A kind says what sort of mistake it
is (`Kind` in `fault.rs`): a wrong type of argument is `Argument`, the right type with a value that makes no sense `Value`.
The machine catches panics at the door of `Interpreter` and reports them as `Internal`; one of these is always a bug.

## Version

The version is in `Cargo.toml`, and *Releasing* in the README has the rest.
