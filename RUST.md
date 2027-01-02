# Moving Ghost from Go to Rust

How the Go implementation was replaced with a Rust one: the plan, the decisions
behind it, and what came of them.

**It is done.** Ghost 1.0 is the Rust implementation, and Go is only in the history of
this repository, last under the tag `v1.0.0-beta.3`. This file stays for its reasons: other files
name its decisions (D1 and on) and the entries of its bug ledger (§4), each of which has a case in
`conformance/`. It speaks of the time it was written in. What Ghost does now is in
[`SPEC.md`](SPEC.md).

Reviewed against `32e1296` (`1.0.0-beta.3`), the documentation at
ghostlang.org, and Lumen at `30d3d31`. Every entry in §4 marked **run** was
reproduced against a binary built from that commit; entries marked **read**
come from the source and have not been reproduced.

**Contents:** [1 Summary](#1-summary) · [2 Decisions](#2-decisions) ·
[3 What parity means](#3-what-parity-means) · [4 Bug ledger](#4-bug-ledger-do-not-carry-over) ·
[5 Docs corrections](#5-documentation-corrections) · [6 Architecture](#6-architecture) ·
[7 Conformance](#7-conformance-suite) · [8 Phases](#8-phases) ·
[9 Parity checklist](#9-parity-checklist)

## 1. Summary

- **The language itself is portable.** Ghost is about 18,800 lines of
  non-test Go with one runtime dependency, and `SPEC.md` already describes
  most of it precisely. The scanner, parser, fault renderer and object methods
  translate almost directly. The evaluator does not: a bytecode compiler and
  virtual machine replace it (D11).
- **Embedding is the hard part, not the interpreter.** Lumen is about 10,500
  lines of Go written against Ghost's Go types: 420 uses of `object.Object`,
  13 module registrations, 7 native-class registrations. A Rust Ghost cannot
  be imported by it, so Lumen is ported too (D1).
- **The current implementation has more wrong than `SPEC.md` §13 records.**
  §4 lists 104 entries. The ones that matter most:
  - `x += 1 + 2` is a type error, because compound assignment binds tighter
    than `+` (L1).
  - `this` is lost inside a callback in a method, so
    `items.map(function(x) { return x * this.n })` fails (L2).
  - Recursing through `list.map`, printing a list that contains itself, or
    asking for an oversized range kills the process with a Go crash that
    `ghost.Execute` cannot recover (C1–C6). An embedding host dies with it.
  - Integer overflow wraps silently (V1).
  - `m.set(k, v)` on a map holding its own `set` runs the built-in *and* the
    user's function (L5).
  - An error in an HTTP handler answers `200` with an empty body and logs
    nothing (S1).
- **Parity is therefore "matches `SPEC.md`, except where §4 says otherwise"**,
  not "matches the Go binary". §7 makes that checkable by machine.

## 2. Decisions

Settled on 2026-12-23. D8 was measured, not argued: see *Memory* in §6. Where they
compete, **speed in games comes first**: Ghost's main use is Lumen, so D8, D11
and §6 are chosen for frame time over simplicity.

| # | Question | Decision |
|---|---|---|
| **D1** | **What happens to Go hosts?** SPEC §1 defines Ghost as "the scripting layer inside a larger Go program". | The Rust crate becomes the embedding API, and Lumen is ported to Rust on top of it. The Go module leaves with 1.0, since Lumen has moved. No C ABI unless another Go host needs one. |
| **D1a** | **Could Lumen be built into Ghost instead?** | No. It stays its own program in its own repository, depending on the `ghost-lang` crate. See *Lumen* in §6. |
| **D2** | **Is 1.0 the Go release or the Rust one?** | Rust. Fixes such as L1 and L3 change what programs mean, so they belong before the stability promise. Go stays at `1.0.0-beta.x` and takes no fixes except security ones. |
| **D3** | **Correct operator precedence?** `a and b ? x : y` parses as `a and (b ? x : y)`, `%` binds tighter than `*`, and nested ternaries are syntax errors. All are documented, so programs may rely on them. | Yes to all: ternary below `or`, `%` level with `*` and `/`, ternary nests to the right, assignment lowest. |
| **D4** | **What does integer overflow do?** Today it wraps. | Raise a `Value` error. An out-of-range literal and `math.lcm` already do. The alternative, promoting to a decimal as `math.pow` and `math.factorial` do, loses precision silently. |
| **D5** | **Must seeded random sequences match Go's?** `random.seed(42)` exposes Go's `math/rand` algorithm, and `math.noise` and Lumen's fixed seed inherit it. | No. Name a small portable algorithm in the spec and promise its sequence from 1.0 onward. Existing seeded worlds and the outputs printed on the docs' neural-network page change once. |
| **D6** | **What replaces `ghost.extend()`?** It loads Go plugins, which Rust cannot. It also fails in any binary built with the release configuration (T1). | Drop it from 1.0. Native extension happens through the embedding API. Revisit with WebAssembly modules, which are portable and sandboxed; a Rust dynamic-library version would inherit the same toolchain-matching problem. |
| **D7** | **Module exports and resolution** (SPEC §13.16, §13.19, open decision 10). | Look next to the importing file first, and then where the path leads from the program's own folder, which is how larger programs write their imports. Nothing else is searched. Only what a file marks with `export` can be imported, as in TypeScript. `export { a } from "path"` and `export * from "path"` pass on what another file offers *(not built: they come with packages, D29, and until then two statements do it)*. There is no `export default`: a thing has one name, and the file says what it is. |
| **D8** | **How is memory reclaimed?** Go's collector handles cycles; plain `Rc` leaks them, and every named function forms one with its scope. | **An incremental tracing collector.** With 100,000 live objects its worst pause was 0.4 ms, against 2 to 13 ms for reference counting with a cycle collector, and it ran the benchmarks up to 1.5 times as fast. It uses more memory: up to 38 MB where counting used 20. |
| **D9** | **Can a string hold bytes that are not UTF-8?** Go's can: `file.read` on a binary file and writing it back is lossless today. Rust's `String` cannot. | No. `file.read` raises a `System` error naming the offset. Binary data gets its own type later. This is a real, small loss of function. |
| **D10** | **Which platforms ship?** Go builds nine, including 32-bit x86 and ARM Linux. | Keep all nine as a target, but make only 64-bit Linux, macOS and Windows block a release. |
| **D11** | **Tree-walking or bytecode?** Go walks the syntax tree. | Compile to bytecode and run it on a virtual machine, from the first version. Then add machine code for the functions that are worth it, as an optional part, before Lumen is ported. See *Compiler and machine* and *Machine code* in §6. |
| **D12** | **What about names only known at run time?** A compiler places variables ahead of time. Two features add names later: `ghost.execute` can declare a variable in the function that called it, and `import *` works inside a function. | `ghost.execute` still reads and changes the variables its caller can use, but names it creates last only for that call, except at the top level of a file or the REPL. `import *` moves to the top level only. No bundled Ghost or Lumen example is affected. |
| **D13** | **What can classes do?** SPEC called the small class model permanent. | It was not, and this replaces it: statics, `public` and `private`, `readonly`, interfaces, abstract classes, `is`, getters and setters, and fields declared by the constructor. An instance has the fields its class declares and no others. See *Classes* in §6. |
| **D14** | **Are the other choices in `SPEC.md` closed?** Several are worded as permanent. | No. Until `1.0.0` any of them can be reopened for a better language. The wording records what was thought at the time, not a promise. A change is written down here before it is built. |
| **D15** | **How are words chosen?** | So that they belong together. `import` and `export`, `public` and `private`, `get` and `set`: knowing one should suggest the other. One idea has one word wherever it appears, and two ideas do not share one. |
| **D16** | **How are variables made?** `name = value` both made one and changed one, so a misspelling made a new variable, and a function could overwrite the file's by accident. | `let` and `const` make them, and `=` only changes one that exists. See *Variables and statements* in §6. |
| **D17** | **Where does a statement end?** Only where the next word could not continue it, so a line starting with `[` was joined to the one before. | At a `;`, as in PHP and JavaScript as it is mostly written. |
| **D18** | **Can a program handle an error?** SPEC said never. | Yes: `try`, `catch` and `throw`. A broken save file must not end a game. |
| **D19** | **How does a program wait for something?** | `async` and `await`, as in JavaScript, on one thread. See *Waiting* in §6. |
| **D20** | **What is the standard library for?** | Any kind of program: games, servers, command-line tools, desktop programs. See *A library for any program* in §6. |
| **D21** | **What becomes of the comparison with Go?** | It has done its work: at `c9b6eda` all 2,421 cases agreed, or differed where §4 says they should. D16 and D17 make programs that Go cannot read, so from there the suite is Ghost's own. `ghost convert` turns older programs into new ones, the cases among them. |
| **D22** | **How does a program add to what a class or function does?** PHP has magic methods for it, other languages decorators. | With functions and classes, and by reading what a class declares while a program runs (`ghost:reflect`). Nothing catches names that do not exist: that would hide misspellings, which are reported now. Decorators were planned and dropped: a call says the same in plain sight. To be looked at again only if Lumen's editor has to have marks on fields. |
| **D23** | **Macros?** | No. Functions, classes and types cover what they would be for, and a program that rewrites itself is harder to read. |
| **D24** | **Is Ghost typed?** | As PHP is: a type can be written for a variable, a parameter, a field and what a function gives back, and holds while the program runs. Code without types works as it does now. See *Types* in §6. |
| **D25** | **Is markup part of the language?** Layouts are calls inside calls, with their options at the end. | Yes, as tags like those of JSX: each is a call of a function with one map. State stays in objects, so nothing like hooks comes with it. Tried on real programs, and kept. `row()`, `column()`, `box()` and `overlay()` made way for it. See *Tags* in §6. |
| **D26** | **What has to wait until after 1.0?** | What only adds something and stands on nothing that 1.0 freezes: `socket`, `crypto`, `database`, `archive` and `log`. Before it come `http` with `fetch` and `html`, `process`, the style of `ghost fmt` (D27), the flags of command-line programs, Lumen and hardening. Machine code came first after all, because Node was several times faster at what games do. |
| **D27** | **What style does `ghost fmt` write?** *(built)* | Laravel's, with an eye for how code looks: imports go by the length of their line, and functions, classes and `return` have an empty line around them. It came before 1.0, because a new style rewrites every file there is. Importing a file runs it, so files are only sorted if all they do is declare something. `ghost check` tells of what is never used. |
| **D28** | **Is there a web framework?** | Yes, after Laravel and written in Ghost, as a program of its own next to `ghost`, as Lumen is. It comes after 1.0, because it needs `database` and `crypto`. `ghost:http` stays the small part that it stands on: routes, requests, answers, files and `fetch`. |
| **D29** | **Are there packages?** | From `1.1` on, before `database`, `crypto` and the framework, which is to be the first of them. They are imported as `"@vendor/package"`, a name that 1.0 keeps free. `ghost install vendor/package` takes one from GitHub, by its tags: nobody has to run a registry. `ghost.toml` says what a program wants, and `ghost.lock` which commit it got and its checksum. A program can give shorter names in its `ghost.toml`, where an alias stands for how a path begins: with `"@tween" = "@kaidesu/tween"` it imports `"@tween"`, and with `"@k" = "@kaidesu"` it imports `"@k/tween"`. They hold in that program only, not in the packages it uses, and reports and `ghost.lock` have the full name. Packages lie in a folder of the program that isn't hidden, since Lumen packs that folder into a game. There is one version of each in a program, or `is` would not know its own classes. Installing runs no code, and a package has only Ghost in it. One that needs a host, such as Lumen, says so. Finding them belongs to `ghost-lang`, so that every host has them. |
| **D30** | **Can a body be without braces?** *(built)* | One statement can, after an `if`, an `else`, a `while` or a `for`, if it begins on the same line: `if (done) break;`. That is how most languages with braces have it. A body on a line of its own still needs them, as the mistake that others are known for is a second line that only looks as if it belonged there. An `if` whose value is used needs them too: there the `;` would end two things. |
| **D31** | **How does Ghost work with many numbers?** *(built)* | With a `Matrix` in `ghost:math`: rows and columns of `float64` or `float32`, side by side in memory. A list asks each number what it is and has sixteen bytes for it, and a faster product alone wasn't enough: in a small language model it was about a fifth of a training step, and loops over rows the rest. It is a class to import and no global name, so that no program of 1.0 changes. It has two dimensions, as more of them bring rules about which one is meant. The functions of `math` take it where they take a list, so there are no second names. `float64` is the usual form, because its answers are those of lists. Two forms are never mixed without a word. `matrix[0]` is an error: the row would be a copy, and `matrix[0][1] = 5` would be lost. What a network is made of, such as `softmax`, stays in Ghost. |
| **D32** | **Can a program extend a class of its host?** *(built)* | If the class is written in Ghost: `Module::written` adds such code to a module, as the library has its own for `App`. A `Class` of Rust values stays as it is. An instance has the fields its class declares, and a Rust value inside of it would need rules for two objects in one. `Module::inside` has the functions that only this code can call, and `Call::import`, `Call::set` and `Call::classes_of` are for a host that puts a program together from its files, as Lumen makes entities of the objects on a map. The language has nothing new: a program can't import by a name that it works out, nor set a field by one. |

## 3. What parity means

Three sources disagree today, so precedence has to be fixed:

1. **§4 of this file** where it names a behaviour.
2. **`SPEC.md`**, including the settled decisions in its §14 (minimum-only
   arity, insertion-ordered maps, cross-type `==` is an error, walking
   assignment with block scopes, short-circuit `and`/`or`, members not in
   lexical scope), until a decision in §2 replaces one (D14).
3. **The Go binary**, for anything neither describes, including exact error
   wording and positions.

The website is not a source: §5 lists where it is wrong.

Parity covers the language, the ten modules and all value methods, the text of
every fault, the CLI and its exit codes, the REPL, and the *capabilities* of
the embedding API. It does not cover Go signatures, the `ghost.extend` plugin
format, `GHOST_DEBUG`'s Go stack, or the random sequence (D5).

## 4. Bug ledger: do not carry over

**Breaks** marks an entry where a program that works today may change
behaviour. All the others turn a crash, a wrong answer or a silent failure
into the right one.

### 4.1 Language

| ID | Today | Rust | Breaks | Evidence |
|---|---|---|---|---|
| L1 | `x += 1 + 2` → `type error: cannot use + when one side is null`. It parses as `(x += 1) + 2`, for every operator at the same or lower precedence. Worse, the assignment has already happened. | Assignment is a statement whose right side is a whole expression. | | run |
| L2 | A callback created in a method loses `this` when a list method calls it. The docs promise it is kept. | A function literal captures `this` with its scope. | | run |
| L3 | `x > 0 and x < 5 ? "in" : "out"` → type error; `true or false ? "A" : "B"` → `true`. | D3. | yes | run |
| L4 | `f().x = 1` calls `f` twice, `l[i++] = 9` advances `i` twice, `x[idx()] += 10` calls `idx` twice. | One place node, evaluated once. | yes | run |
| L5 | Calling a map entry whose name is also a map method runs the built-in first, then the entry. A module exporting `get` cannot be called: `st.get()` → `map.get() expects between 1 and 2 arguments`. | A function wins and the built-in never runs. Any other entry leaves the built-in alone, so `{length: 3}.length()` works. | | run |
| L6 | Defaults are evaluated in the defining scope: `function g(a, b = a)` and `m(x = this.n)` both fail. SPEC §8.7 says otherwise. | Evaluate left to right in the call's own scope. | | run |
| L7 | A default is evaluated even when the argument is supplied. | Evaluate only when missing. | yes | run |
| L8 | An error in a default is stored as the parameter's value and surfaces only when the body uses it; if the body never does, the error is lost. | Raise it at the call. | yes | run |
| L9 | Defaults run in Go's random map order. | Declaration order. | | read |
| L10 | `function g(a = 1, b)` called as `g(5)` passes the arity check, then `b` is undefined. | Check each required parameter by position. | | run |
| L11 | Callbacks use a second, weaker call path: no rest parameters (`...xs` receives one bare value), no arity check, no trace frame. | One call path for everything. | yes | run |
| L12 | `[1, 2].map(type)` is refused: only Ghost functions may be callbacks. | Accept anything callable. | | run |
| L13 | `math.sqrt` cannot be read as a value, only called. | Reading it yields the function. | | run |
| L14 | `break` outside a loop does nothing at top level, ends a function early, and acts as `continue` in an `each` callback. | Syntax error unless inside a loop in the same function. | yes | run |
| L15 | A missing `}` at the end of a file is accepted. | Syntax error pointing at the opening brace. | yes | run |
| L16 | `function f(a b)`, `function f(a, a)`, `class 5 {}` are accepted. | Syntax errors. | yes | run |
| L17 | Several malformed statements parse to nothing with no error. | Every rejected statement reports. | yes | read |
| L18 | `for (i = 0; i < 3) {…}` reports "expected `:`" at the closing brace. | Say that the increment clause is missing. Allow empty clauses. | | run |
| L19 | `trait B { use A }` is an error whose text says `use` works inside a trait. | Fix the message; composing traits is a separate feature. | | run |
| L20 | Identifiers absorb `? # & \| @ $`: `x?1:2` is a name, `a&&b` is one undefined variable. | Letters, digits and underscore, as documented. Suggest `and` for `&&`. | | run |
| L21 | A NUL byte silently ends the program. | Syntax error. | | run |
| L22 | A UTF-8 byte-order mark is an unexpected character. | Skip it. | | run |
| L23 | `1e+5` and `1E5` are syntax errors, as is `-9223372036854775808`, which `math.smallestInteger` can hold. | Accept all three. | | run |
| L24 | `console.log([1, 2,])` is an error, though maps allow a trailing comma. | Allow in lists, calls and parameters. | | run |
| L25 | A block that runs nothing has no value rather than `null`: `z = while (false) { 1 }` then `console.log(z)` is an internal error. | `null`. | | run |
| L26 | A library function that answers nothing has no value rather than `null`: `x = console.log("a")` then `console.log(x)` is an internal error, as is `console.log(file.write(…))`. | `null`, as from a Ghost function that returns nothing. | yes | run |
| L27 | "The end of the file cannot start an expression" is the one message that starts with a capital. | Lower case. | | run |
| L28 | A block comment swallows the character after it. `/* c */x = 1` is a syntax error, and with a newline there every later position is one line too low. | A comment ends at its `*/`. | | run |
| L29 | A backslash at the end of a line inside a string loses a line from every later position. | Count it. | | run |
| L30 | An assignment can be used as a value, and goes wrong: `x = a.b = 5` stores the old `a.b` in `x`, and `y = x += 1` is an internal error. | Assignment is a statement, so both are syntax errors. | yes | run |
| L31 | Some syntax errors are only found when the line runs, after everything before it has: `5++`, `a."b"`, a `...` or `use` out of place, `constructor = 5`, a field and a method of one name. | Reported before anything runs. A name clash with an inherited member still has to wait. | yes | run |
| L32 | One mistake is reported several times at one place, or one column further on at the end of a file. | One report for each place. | | run |
| L33 | Reserved words cannot follow `.` or be map keys (SPEC §13.24). | Allowed, except that `true`, `false` and `null` stay values as keys and `.new` keeps its message. | | run |
| L34 | `%` has no compound form, unlike every other arithmetic operator (SPEC §12). | `x %= 3`. | | run |
| L35 | A misspelled name is only compared with the names of the block it is in: `counter = 1; function f() { return countr }` gets no suggestion. | Every name the code can see. | | run |
| L36 | `i = 5; for (i = i; i < 7; i++)` compares null with 7, because the first value is worked out with the loop's own `i` already there. | The first value is worked out before the loop's variable exists. | | run |
| L37 | A suggestion may be one slip further off than the rule says, and for short names that is any name: an undefined `a`, `foo` or `i` is answered with "did you mean `os`?". | Keep to the rule: one slip in three letters, and no more than three. | | run |
| L38 | A method whose `return` fails is missing from the report's calls, though one that fails anywhere else is there. | Every call in flight is named. | | run |
| L39 | A method read from an instance forgets it: `list.map(scale.apply)` fails at its first `this`. | It keeps the instance. Reading it twice gives equal functions. | | run |
| L40 | `super` by itself is a value that prints as `super` and does nothing. | Syntax error unless a method, a property or, in a constructor, a call follows. | yes | run |
| L41 | `new` sets the fields before it counts the constructor's arguments, so a refused call has already run them. | Count first. | yes | run |
| L42 | A function held in a field cannot be called through it: `button.click()` says there is no such method (SPEC §13.23). | It is called. A method of the same name wins. | | run |

Already open in `SPEC.md`, and simplest to build in from the start: §13.16 and
§13.19 (D7), and §12's `math.floorDiv`.

### 4.2 Crashes

`CLAUDE.md` says a Ghost program cannot take the host down. Go cannot recover
a stack overflow or an exhausted heap, so C1–C6 and C9 end the process, host included.

| ID | Today | Rust | Evidence |
|---|---|---|---|
| C1 | Recursion through `list.map` resets the depth counter and overflows the stack. | Depth belongs to the interpreter, not the scope. | run |
| C2 | `l.push(l)` followed by printing, or a self-containing map compared, or either JSON-encoded or given to `math`, overflows the stack. | Printing shows `[...]`, comparison tracks visited pairs, `json.encode` and `math` raise a `Value` error. | run |
| C3 | Three million nested parentheses overflow the parser. | Nesting limit, reported as a syntax error. | run |
| C4 | Eight million consecutive comment lines overflow the scanner. | Skip comments in a loop. | run |
| C5 | `l[99999999999] = 1`, `1..100000000000`, `"ab".repeat(99999999999999)` and `math.zeros(99999999999)`, or as many from `linspace` or `reshape`, exhaust memory. | Check the size first and raise a `Value` error. Hosts can set the limit. | run |
| C6 | `math.identity(200000)` does the same through its product. | The same check, on the total. | run |
| C7 | `list.chunk` with a huge size, `math.randomInt` over the full range, `math.percentile` at `NaN`, `json.encode([{1: 2}])`, and registering an empty HTTP path, or one twice, are each reported as an internal error. | Ordinary results or ordinary faults. | run |
| C8 | `math.isPrime(9223372036854775783)` did not finish in 5 seconds; the divisor check overflows, so it cannot. | Deterministic Miller–Rabin. | run |
| C9 | `class A { c = new A() }` followed by `new A()` overflows the stack: setting a field does not count as a call. | It counts. | run |

### 4.3 Values

| ID | Today | Rust | Breaks | Evidence |
|---|---|---|---|---|
| V1 | `9223372036854775807 + 1` → `-9223372036854775808`. Also `*`, `++`, `--`, negation, `math.abs`, `math.sum`, `math.multiply`. | D4. | yes | run |
| V2 | `2 == 4/2` is true, but `m[2]` and `m[4/2]` are different entries. `0.0` and `-0.0` also differ. | Equal numbers are the same key. `NaN` as a key is a `Value` error. | yes | run |
| V3 | Map keys are compared by a 64-bit hash alone, so a collision merges two keys. | Compare the keys. | | read |
| V4 | `math.floor(math.nan)` and `math.floor(1e300)` → `-9223372036854775808`. | Leave a value outside the integer range as a decimal. | yes | run |
| V5 | `isOdd()` on `9007199254740993` is false. `math.floor`, `round`, `arange`, `unique` and `mode` lose its last digit too. | Integer arithmetic for integers. | | run |
| V6 | `[1, 2][1.9]` reads index 1; `math.gcd(4.5, 1.5)` truncates and answers 1. So does every position, count and size given to a method. | Refuse a number that is not whole. | yes | run |
| V7 | `1e300` prints 301 digits; infinity prints as `+Inf`. | Exponent form beyond 21 digits, `Infinity`, `-Infinity`. | yes | run |
| V8 | `"inf".toNumber()` and `"0x1p4".toNumber()` succeed through Go's parser. | Ghost's own number syntax only. | yes | run |
| V9 | `"%d".format(5)` → `%!d(string=5)`; a missing argument → `%!s(MISSING)`, and one too many → `%!(EXTRA …)`. | `%s` and `%%`; anything else is an argument error. | yes | run |
| V10 | `toString()` is missing on maps, functions, classes and instances. SPEC §7 calls it universal. | Every value has it; an instance's own method wins. | | run |
| V11 | `["1", 1]` prints `[1, 1]`. | Quote strings inside collections. | yes | run |
| V12 | `reduce` without a seed passes index 0 for the second element. | Pass 1. | yes | run |
| V13 | Removing an element while looping over the list repeats later ones: `1 3 4 4`. | Loop over a snapshot, as maps do. | yes | run |
| V14 | `trimStart()` and `trimEnd()` leave spaces that `trim()` removes, such as a no-break space. | All three agree. | yes | run |
| V15 | `(1250).round(-2)` leaves a whole number as it is, while `(1250.5).round(-2)` and `math.round(1250, -2)` answer 1300. | 1300 from all of them. | yes | run |

### 4.4 Standard library

| ID | Today | Rust | Breaks | Evidence |
|---|---|---|---|---|
| S1 | An error in an `http` handler is discarded: `200`, empty body, nothing logged. | `500`, and the fault on the report writer. | | run |
| S2 | Handlers run concurrently on shared state. The race detector reports races on the output writer. | One interpreter thread serves requests in turn. SPEC §4 already calls Ghost code single-threaded. | | run |
| S3 | `http.listen` runs its "ready" callback before binding, so it runs even when the port is taken. | Bind, then call. Propagate the callback's error. | | run |
| S4 | `json.decode` returns keys in an order that changes between runs. SPEC §13.5 calls it repeatable. | Source order. | | run |
| S5 | `json.decode` passes integers through floating point: `9007199254740993` → `…992`. | Keep integers exact. | | run |
| S6 | `json.encode({a: []})` → `{"a":null}`. | `{"a":[]}`. | yes | run |
| S7 | `json.encode` writes dates, durations and functions as `null`. | Dates and durations as ISO strings; anything else a `Type` error. | yes | run |
| S8 | `json.encode` sorts keys and escapes `<`, `>`, `&`, U+2028 and U+2029. | Keep insertion order; do not escape. | yes | run |
| S9 | `random.random(-5, -1)` and `random.random(-10)` ignore their bounds. | Honour them. | yes | run |
| S10 | `math.min(math.nan, 1)` is `NaN` but `math.min(1, math.nan)` is 1. The same goes for `max` and `maximum`; `median`, `percentile` and `mode` answer some other number, and `math.sort` leaves the list out of order. | `NaN` whenever one is present. Sorting puts it last. | yes | run |
| S11 | `math.transpose` turns integers into decimals and corrupts large ones. | Move values, do not convert them. | | run |
| S12 | `math.matmul` reports errors as `math.dot()`. An error in the second matrix is reported for argument 1. | Its own name, and the right argument. | | run |
| S13 | `date.ofInZone(…, "Local")` returns the machine's zone, which the module promises never to do. An empty zone is accepted as UTC. A date read by `parseISO` with the offset of the machine's zone gets that zone. | A date read from text has only its offset. The other two are `Value` errors. | yes | run |
| S14 | `differenceInDays` between years 1000 and 2024 → 106751, the limit of Go's durations. `toUnixNano` wraps outside 1678–2262. | Correct answers, or a `Value` error where none fits. | | run |
| S15 | `addHours` and `addMonths` with large counts wrap to unrelated dates. | Dates go from the year -9999 to 9999. Past either is a `Value` error. | | run |
| S16 | `date.format(d, "yyyy-MM-dd at HH:mm")` → `2024-01-02 AMt 00:00`. Literal text cannot be written. | Quote literals with `'…'`, as date-fns does. | | run |
| S17 | `date.parseISO("2024-01-15T09:30")` is refused, and so is `T09:30:00`, but `T9:30:00Z` is accepted. | Accept missing seconds and a missing zone, read as UTC. An hour has two digits. | | run |
| S18 | `console.read()` throws away everything after the first line when input is piped, so a second read answers `null`. | Keep what was read ahead. | | run |
| S19 | Printing an `http` request shows its fields in random order. | Declaration order. | | run |
| S20 | `math.combinations(62, 31)` → `465428353255270850`, wrong from the twelfth digit, though the answer fits. Larger ones and `permutations` are as far out. | Exact while it fits, and right to the last digits of a decimal beyond that. | | run |
| S21 | A seed gives the numbers of Go's `math/rand`. | D5: xoshiro256++, started by SplitMix64. `library/random.rs` says how its numbers are brought into a range, and none of it changes after 1.0. | yes | run |
| S22 | `file.copy("a", "a")` empties the file. | Leave it as it is, also when the two names are links to one file. | | run |
| S23 | `json.encode({1: "a", "1": "b"})` keeps one of the two, and not always the same one. | A `Value` error. | yes | run |
| S24 | `ghost.identifiers()` answers only with the names of the innermost block, in any order. SPEC promises every name in scope. | Every name in scope, the nearest first. | yes | run |
| S25 | A time that clocks skip becomes an earlier one west of Greenwich and a later one east of it, and of a time they show twice it is the first in one and the second in the other. So `startOfDay` can answer with the day before, and adding no days can move a date by an hour. | As in JavaScript: later by what was skipped, and the first of two. Adding nothing changes nothing. | | run |
| S26 | `date.addDuration(a, date.durationBetween(b, a))` can miss `b` by days if `b` is the earlier one. SPEC promises that it never does. | It is worked out from `a`, in the order it will be added. | yes | run |

### 4.5 Modules, tooling and embedding

| ID | Today | Rust | Breaks | Evidence |
|---|---|---|---|---|
| T1 | `ghost.extend()` answers "plugin: not implemented" in any binary built with `CGO_ENABLED=0`, which the releases in Go set. | D6. | | run |
| T2 | Inside `sub/outer.gs`, `import "inner"` does not find `sub/inner.gs`. The help text says it looks "next to the file importing them". | D7. | yes | run |
| T3 | Importing a module that failed once reports a circular import the second time (seen in the REPL). | Forget the failure. | | run |
| T4 | An imported module prints its names in random order. | Declaration order. | | run |
| T5 | `os.args()` includes Ghost's own flags: `ghost -t x.gs a` → `[-t, x.gs, a]`. The docs say element 0 is the script. | Start at the script. | yes | run |
| T6 | After `ghost.execute(…)`, a report for the calling file quotes no source, because the string replaced it, and a fault in the string claims to be in that file. | Give evaluated text its own source. | | run |
| T7 | An unknown flag is reported in the format of Go's `flag` package, and the exit code is 0. | A Ghost message, exit code 2. | yes | run |
| T8 | A module exports everything at its top level, its own imports included (SPEC §13.16). | D7: `export` in front of `name = value`, a function, a class or a trait, and `export { a, b as c }` for anything else, an import among them. `export` stays a name everywhere else. | yes | run |
| T9 | `import *` takes whatever is there when it runs, even from a file that the program has only just written. | The names are read before the program starts (see *Compiler and machine* in §6). A file that is not there by then is an import error that says so. | yes | run |
| T10 | A name that `ghost.execute` creates inside a function or block is a variable of it from then on. | D12: it lasts as long as that text runs. At the outermost level of a file it stays. | yes | run |
| T11 | At the prompt, a function that returns nothing answers `null`, but `console.log()` answers nothing at all. | `null` is not shown, wherever it comes from. `console.log(x)` shows it. | | run |
| T12 | At the prompt, a fault in a function from an earlier line is shown under the line typed last. | Under its own line. | | run |

### 4.6 Intentional behaviour to keep

These look like bugs and are not; SPEC records each as a choice. `file.write` refuses to create
a file. A line starting with `[` or `(` continues the previous one, and `++` is
postfix only. `0` and `[]` are truthy. `sort` wants a numeric comparator.
Extra arguments are dropped.

One case SPEC does not settle: importing a module copies its values, so after
`st.inc()` changes a module's `count`, `st.count` still reads the old one.
Keep it, but record it when D7 is decided.

## 5. Documentation corrections

The site describes an older language in several places. Those marked † teach
the opposite of what `1.0.0-beta.3` does and are worth fixing now.

| Page | Says | Actually |
|---|---|---|
| Getting started, operators, control flow † | `and`/`or` do not short-circuit | They do |
| Syntax, variables † | Blocks do not introduce a scope | They do |
| Variables, functions † | Assignment in a function always creates a local | It rebinds an outer variable if one exists |
| Strings † | `toNumber()` gives 0 for non-numbers | It raises a value error |
| Classes | Callbacks in a method keep `this` | Not when a list method calls them (L2) |
| Functions | Defaults run in the function's own scope | They do not (L6) |
| Modules | Paths are relative to the importing file | They are not (T2) |
| Control flow | `break` is not allowed at top level | It is silently ignored (L14) |
| http | The `listen` callback runs once the server is up | It runs before (S3) |
| os | `args()` element 0 is the script | Not when flags are passed (T5) |
| Getting started, download | `go install ghostlang.org/x/ghost` | There is no Go package at the module root; it is `…/ghost/cmd` |
| Lists | Closing paragraph: no `indexOf` or positional insert | All three exist and are listed above it |

At cutover, rewrite *Embedding* and *Scanning* (both are about Go types), drop
`ghost.extend` from *ghost*, and replace every `go install` / `go get`.
`SPEC.md` needs its own pass: §1's "Go program" and "tree-walking interpreter",
§5's version `0.30.0`, the architecture in §6, §11's "UTC-only" dates, and all
of §10.3. The site's installation page should give the command
for `install.sh`, which replaces the Homebrew tap.

## 6. Architecture

### Layout

One Cargo workspace in this repository, so issues and history stay in place.

| Crate | Contents | Replaces |
|---|---|---|
| `crates/ghost-lang` | Library: scanner, parser, compiler, virtual machine, values, faults, standard library. `http` and `time-zones` are features, so hosts can leave them out. | Every package except the next two |
| `crates/ghost-cli` | The `ghost` binary and REPL | `cmd`, `repl`, `log` |
| `conformance` | The runner in §7; not published | |

The crate name `ghost` is taken on crates.io. `ghost-lang` was unclaimed when
checked, so reserve it early.

### Design choices

- **One implementation of each operator.** Go spells arithmetic out in the
  evaluator, the constant folder and `math`. Rust gets one checked `ops`
  module that the machine, the compiler's constant folding and `math` all call.
- **One call path** for functions, methods, constructors, callbacks and host
  calls, owning arity, defaults, `this`, depth and trace frames. This removes
  L2, L6–L12 and C1 together.
- **An `Interpreter` value owns all state**: modules, schemes, source texts,
  random generator, limits, output. Go keeps most of that per process, so two
  embedded instances interfere with each other. This supersedes SPEC §14's
  decision to leave registration global, since a new API can do it at no cost.
- **Errors are `Result<Value, Box<Fault>>`.** An error is no longer a value
  that can be stored by accident (L8). The renderer ports line for line.
- **`break` and `continue` are jumps** the compiler resolves, so they cannot
  leak out of a function (L14).

### Compiler and machine

```
source → scanner → parser → syntax tree → compiler → bytecode → machine
```

The compiler replaces both the optimizer and the evaluator. Building the
machine first, rather than a tree-walker to be replaced later, avoids writing
the semantics twice. The Go binary and §7 do the job a reference tree-walker
would have done.

- **Register-based**, one function per chunk, with constants alongside. It needs
  more care in the compiler than a stack machine, but runs fewer instructions
  for the same work, which is why Lua uses one.
- **Every instruction maps to a source span.** Reports must stay identical, so
  the table is part of the compiler from the first instruction. It sits beside
  the code and is read only when something fails.
- **Local variables live in registers.** A variable captured by a closure
  moves to a shared cell, and a loop makes a fresh cell each time round, which
  keeps SPEC §14 decision 9.
- **Assignment needs a check at run time.** `x = 5` in a function changes an
  outer `x` only if one exists *by then*, and declares a local otherwise. The
  compiler knows which registers could be meant; unset ones hold a marker, and the
  instruction takes the nearest one that is set. Usually there is only one
  candidate and no check.
- **File-level names have numbered places in a table,** so functions can refer to
  names declared later without looking anything up.
- **`import *` is settled before the file runs.** What a module exports can be
  read off its source without running it, so the compiler looks there and knows
  every name.
- **In the REPL, under `-i`, and in a file that uses `ghost.execute`,** names can
  still appear that the compiler has not seen. There, a name it does not know is
  given a place in the table and checked when it is used, as any name is that may
  not be set yet. Other files pay nothing for this.
- **An import is a call.** Running a module's file pushes a frame like calling a
  function does, so a long chain of imports uses none of the native stack.
- **Blocks still have values.** `if` and `switch` answer their last expression,
  so the compiler tracks whether a result is wanted. A construct that produces
  nothing gives `null` (L25).
- **Ghost calls do not use the native stack.** Frames are on the heap, and the
  4,096 limit is a counter. The exception is a library function that calls back,
  such as `list.map`: each one nests the machine natively, so that nesting has a
  lower limit of its own, reported the same way. A host may call Ghost from a
  small stack, so the limit cannot assume a large one.
- **The machine can stop itself.** Counting backward jumps and calls lets a
  host interrupt an endless loop, which Go Ghost cannot do.
- **Bytecode is private.** Nothing saves or loads it in 1.0: `lumen package`
  keeps shipping source, and the format stays free to change. A debug flag
  prints it for working on the compiler.

### Variables and statements

```ghost
import { clamp } from "helpers";

const LIMIT = 100;
let total = 0;

export function add(amount) {
    total = clamp(total + amount, 0, LIMIT);
    return total;
}

for (let i = 0; i < 3; i++) { add(i); }
for (let name, score in scores) { console.log(name, score); }

let [first, second] = pair;
let { x, y: height } = point;
```

- **`let` makes a variable in its block, and `const` one that cannot be assigned
  again.** What a `const` holds can still change inside, as in JavaScript.
  `let name;` is `null` until it is assigned.
- **Assigning to a name that was never made is a fault, found before the program
  runs,** with the nearest name suggested. So is making one twice in one block, and
  assigning to a `const`.
- **An inner block may use a name again,** and has its own variable then. A name
  means the inner one in the whole block: using it before its `let` is a fault,
  not a look at the outer one.
- **A loop says `let` or `const` too,** and each turn has its own variable.
- **Statements end with `;`.** One that ends with a block needs none: `if`, loops,
  `switch`, and functions, classes and traits that are declared rather than
  assigned. The last statement before a `}` or the end of the text may leave it
  out, so that `{ 1 }` can be a value and the prompt stays pleasant.
- **A `(` or `[` that starts a line never belongs to the line before.** Without a
  `;` in between, the report is that one is missing.
- **`let`, `const` and `export` become reserved words.** They still work after a `.` and as
  keys of a map.

No instruction has to ask any more whether a variable exists yet, except where
one is used by a function that may run before its `let`.

Built. A missing `;` is reported at most three times in a file, since a program
without any has one mistake and not hundreds. `ghost convert` cannot always know
whether an assignment in a function meant a variable of the file declared further
down or one of its own. It takes the first, and if that is wrong the program says
so when it runs. One benchmark, `grid`, came out 12% slower while executing the
same number of instructions: how the compiler lays out machine code. Phase 4c found
the cause and removed it (see *Performance*).

### The rest of the language

| Added | What it does |
|---|---|
| `(a, b) => a + b` *(done)* | A function whose value is the expression. With a block, it uses `return`. |
| `a?.b`, `a?.b()`, `a?.[b]`, `a?.()` *(done)* | `null` if `a` is `null` |
| `a ?? b` *(done)* | `b` if `a` is `null` |
| `{...map, key: value}` *(done)* | Spreads a map in a map |
| `{ [kind]: value }` *(done)* | The value of `kind` is the key, where `kind` alone is the word |
| `0..<n` *(done)* | A range that stops before its end |
| `1_000`, `0xff`, `0b1101` *(done)* | Numbers that are easier to read (issue #106) |
| `function f({ a, b = 1 })` *(done)* | Takes a map or an instance apart in the parameters |
| `enum State { Idle, Running }` *(done)* | A few named values. A misspelled one is a fault. |
| `case is Type` *(done)* | Chooses a `switch` case by type |
| `try { … } catch (error) { … }`, `throw error` *(done)* | Handles and raises errors. `try` gives back a value, as `if` does. See below. |
| `yield` | A function that gives its values one by one, for `for … in`. It shares the machinery of `async`. *(done)* |

- **Errors.** *Built.* SPEC §8.11 has the rules and `docs/errors.md` is the page for the
  documentation site. Only an `Error` can be thrown, so whoever catches one can count on
  its `message`, `kind`, `cause` and `report()`. A class that `extends Error` can say
  more, and its name is what the report begins with. There is no `finally`: nothing in
  Ghost stays open that would have to be closed. Which errors a `catch` gets may be
  chosen by type once there are types.
- **Short forms.** *Built.* SPEC §8.4 and §8.7 have the rules, and
  `docs/short-forms.md` is the page. `??` binds tighter than a comparison, unlike in
  JavaScript, because `a ?? 0 > 5` is only ever meant as `(a ?? 0) > 5`. After `=>`
  there can be an assignment, for the many callbacks that do nothing else:
  `list.each(n => total += n)`.
- **Taking values apart.** *Built.* SPEC §8.3 has the rules. A pattern can stand where a
  variable or a parameter is made, so also in a loop, and takes apart instances as well
  as maps. Its defaults count for `null`, as `??` does, because a map answers `null` for
  what it does not have. Patterns do not nest: one that does is harder to read than two
  lines.
- **Enums.** *Built.* SPEC §8.8 has the rules, and `docs/enums.md` is the page. A case is
  one instance, so comparing two is as fast as anything is. Every case has a value, unlike
  in PHP, where a second sort of enum has them. Cases that carry data of their own, as
  in Rust, are left out: a few classes and `case is Type` do that.
- **Only `false` and `null` count as false.** *Built,* for `if`, `!`, `and`, `or` and
  `? :` alike. `and` and `or` take any value and answer `true` or `false`; `??` is for
  defaults. Someone who comes from JavaScript will write `name or "nobody"` and would
  get `true`, so a value written out beside `and` or `or` is a syntax error that says
  what to write instead.
- **Taken out.** *Done:* `function` in front of a method, imports without braces, and
  `math.randomInt` with `math.randomSeed`, since `random` is a module of its own. It has
  `random.integer(low, high)`, always with both bounds: `randomInt(6)` began at 1,
  where `random.random(6)` begins at 0. Each is reported with what to
  write now, and `ghost convert` rewrites the first two.
- **Kept:** `if` and `switch` give back values, `5 == "5"` is a fault, `length()`
  has its parentheses, and `list[-1]` is `null`.
- **Types** such as `hit(target: Enemy, damage: number)` are a step of their own,
  below. Until then a `:` in those places is reported as reserved for them.
- **Tools:** `ghost fmt` writes one style, `ghost check` finds what can be found
  without running, also as JSON for editors and agents, and `ghost test` runs
  tests.

### What the terminal shows

Reports should be a pleasure to read, and so should everything else `ghost` prints:
the prompt, `check`, `test`. Charm's Bubble Tea and Lip Gloss are the model. The
look was drawn and agreed before being built. Reports have it now:

```
 TYPE ERROR   Can't add a number and a string

  shop.gs:4
  3 │   let subtotal = price * count;
  4 │   return subtotal + label;
    │          ───┬────   ──┬──
    │             │         ╰ string  "each"
    │             ╰ number  24

  Try  put it in a template
       return `${subtotal}${label}`;

  called from  total()  shop.gs:9
```

What a report does:

- **Say what was in the values,** not only their types: `number 24` under one side
  of the `+`, `string "each"` under the other.
- **Show the lines around the mistake,** coloured as code.
- **Offer the corrected line** where Ghost knows it, ready to copy.
- **Speak plainly.** "There is no variable called `totl`", then "Did you mean
  `total`?"
- **Say where a bad value came from.** For `player.name` when `player` is `null`, the
  line that gave `player` its value, and what makes that `null`.
- **Put several mistakes in one list,** with how many there are.
- **Fold up what repeats:** "the same call 4,093 more times".
- **Fit a narrow window,** and stay readable without colour.

There are three layouts of the same facts. The one above is for a program that is
run in a terminal. The prompt has a shorter one with a bar down its side, for the
code is on the line above. A file or a pipe gets plain text without boxes or colour,
as in SPEC.md §8.11, which is also what the cases compare.

None of this costs a program anything until it fails. The machine notes which value
was at fault and nothing else. `explain.rs` then reads the source again to find the
code each value came from, so what a report says of an origin is only said when it is
certain: of a variable that is never changed, or a parameter whose call is known.

`ghost check --json` is for programs that read reports.

`ghost test` shows only what differs between two lists or maps, with the path to each
place:

```
 ASSERTION ERROR   world is not as it should be in 2 places

  world.test.gs:4
  3 │   test("the world is made", () => {
  4 │       assert world == { size: 4, rooms: [{ doors: 1 }] };
    │              ──┬──
    │                ╰ map  {size: 3, rooms: [{doors: 2}]}

  world.size is 3, not 4
  world.rooms[0].doors is 2, not 1
```

That works because **`assert` is a word of the language** and not a function. A function
only gets the answer of `player.health == 90`, which is why other languages have
`expect(player.health).toBe(90)` and dozens of matchers besides. The compiler sees both
sides, so one word and the operators everybody knows say as much, and `assert` is of use
outside of tests, too. `test` and `fails` need nothing from the language, so they are in
`ghost:test`.

**Still to come:** a way to look around after a crash, with the calls on one
side and their variables on the other, and a watch mode that runs a program again
when a file is saved and says when a mistake is gone.

What a report says is worked out in one place, `render/parts.rs`, apart from how it is
drawn. A program that runs Ghost and has a window, as Lumen does, asks for those parts
and draws them there. Reports and `ghost:terminal` measure text and colour code in the same
way, but reports keep to the sixteen colours that a reader has chosen.

### Waiting

```ghost
import { fetch } from "ghost:http";

async function price(item) {
    const answer = await fetch(`https://shop.example/${item}`);
    return answer.json().price;
}

const [tea, cake] = await Promise.all([price("tea"), price("cake")]);
```

- **An `async` function answers a promise at once,** and `await` waits for one. A
  file may use `await` outside any function.
- **All of Ghost runs on one thread,** and other code only runs at an `await`. Two
  functions can never change one thing at the same moment.
- **What waits:** the network, other programs, timers and long file work. The work
  itself happens on the system's side or on a helper thread that never sees a
  Ghost value.
- **An error in a promise is raised where it is awaited.** One that nobody waits
  for is reported and ends the program, instead of vanishing.
- **A paused function keeps its own piece of the stack,** set aside at an `await`
  and put back afterwards. Functions that never wait pay nothing.
- **The host owns the clock.** `ghost` runs until nothing is left to wait for. Lumen
  gives waiting functions a turn each frame, so a scene can be written from
  top to bottom: `await say("Hello"); await wait(2);`.

This is built, and `fetch` came with the library (4f). SPEC §8.12 has the rules.
What was decided on the way:

- **No `then`.** `await` says the same, and one way is enough. `new Promise()` takes no
  function either: `resolve` and `reject` are methods of the promise.
- **A paused function moves out of the stack and back.** What it has in registers is copied
  into the heap at an `await` that has to wait, and back when it goes on. Each function runs
  where the stack ends just then, so calls stay as fast as they were.
- **A failure is lost once nobody can get at its promise any more,** which the collector finds
  out. A call whose answer is thrown away, such as `save();`, is known at once.
- **`timer.wait` is in milliseconds, as `os.sleep` is.** Lumen can offer a `wait` in seconds.
- **`Interpreter::begin` and `turn` are what a game uses.** Every timer finds the clock at its
  own time, so a program does the same whether frames are short or long.
- **`Call::work` runs a job on a thread,** and `Call::promise` is for what happens at some
  time. Neither lets another thread near a value of the program.

- **Everything that waits is ended with `stop()`,** a method of every promise, and what it waits
  for ends with it. So a timer, a scene, a download and a program that was started need no words of
  their own. Whoever waits for something that is stopped goes on with `null`: a scene that is
  skipped leads on to the next level, and is no failure. Nothing can catch it, as with a generator
  that is not asked again.

### A library for any program

What there is stays: `console`, `math`, `random`, `date`, `json`, `file`, `path`,
`os`, `http`, `ghost`. In the order things are needed:

| Step | Module | What for |
|---|---|---|
| **1. Foundations** | `Bytes` *(done)* | Files, networks and pictures are not text (D9) |
| | `Pattern` *(done)* | Regular expressions kept as values, with what each group matched |
| | `Set`, and `sortBy`, `groupBy`, `sum` and others on lists *(done)* | What every program ends up writing |
| | `base64`, `hex`, `url`, `csv`, `toml` *(done)* | Beside `json`, and like it with `encode` and `decode` each |
| | `timer` *(done)* | `wait`, `every`, `after`, and `now` to measure with |
| **2. Servers and the web** | `http` *(done)* | `fetch`; a server with status, headers, cookies, routes, queries, files and web sockets |
| | `html` *(done, as part of the language)* | Pages made of *Tags*, below, with everything escaped that is put in |
| **3. Tools** | `process` *(done)* | Run other programs, read what they print |
| | `terminal` *(done)* | *Programs in the terminal*, below. It comes first |
| | `test` *(done)* | For `ghost test` |
| **After 1.0** (D26) | `socket` | Plain TCP and UDP |
| | `crypto` | Hashes, signatures, passwords, unguessable numbers |
| | `database` | SQLite first, one set of functions for any other later |
| | `archive` | Zip and gzip |
| | `log` | For programs that run for months |
| **Desktop and games** | From Lumen and Rune | Windows, drawing, sound, input |

- **What is made with `new` has a capital and needs no import,** as `Promise` and `Error`
  have: `Set`, `Bytes`, `Pattern`. They are written in Rust, so they are fast and can't be
  extended. A program's own class of the same name wins.
- **Any instance can be the key of a map,** as itself. Sets needed it: what has been hit
  or visited is mostly an instance.
- **Every module is audited like `math` and `date` were:** complete for its job,
  named by the rules in SPEC §7, words in pairs (D15).
- **Big parts are optional when building,** so that a game does not carry a
  database, and Ghost stays small inside another program.
- **Three of these should not be our own:** encryption for `https` (`rustls`),
  password hashing, and SQLite, which is C. Each goes through the rules in
  *Dependencies* when it is reached. The rest is `std` and our own code.
- **What does not belong here comes from packages,** which come after 1.0 (D29).

**Routes** are written as in Laravel: in a file of their own, `routes/web.gs`, with a
class whose static methods name what answers each address. Not with marks on methods.
This is built, with the methods themselves in place of their names:

```ghost
Route.get("/", Home.index);
Route.resource("/towers", Towers);
Route.get("/towers/{id}", (request, id) => Tower.find(id));

Route.group({ prefix: "/admin", middleware: signedIn }, () => {
    Route.post("/towers", Towers.store);
});
```

What was decided on the way, beside SPEC §9.11:

- **What a function gives back is the answer,** and no longer what it prints. That breaks every program with
  `http.handle`, which there are few of.
- **`listen()` doesn't wait.** The program goes on, and ends once its servers do. So it takes no function to call when
  it is ready.
- **`localhost` unless told otherwise.** Go listened to everybody.
- **The part in Ghost is in `http.gs`:** routes, middleware and what becomes of a fault. Rust has the network and
  whatever reads bytes. It costs 30 µs for a request in all, and 12 MB for the whole program.
- **Answers in pieces** (`stream()`, `events()`, generators, and `stream: true` for `fetch()`) go on when their reader leaves,
  because the function may be in the middle of something. The first `write()` that reaches nobody is `false`, and the
  second stops a function that never looks. So a loop that forgets about it ends, and none is stopped by surprise.
- **gzip is Ghost's own,** 1,000 lines with its tests (`gzip.rs`). It ends within 3% of the size that zlib reaches, in
  half the time, and unpacks nearly as fast, for one dependency less. It works on the thread of the connection, so the
  program goes on meanwhile.
- **A socket is an answer** like `stream()` and `events()`, and no kind of route of its own. So middleware, parameters
  and `abort()` go for it without another rule. What `connect()` gives is the same class, which makes a program of
  both sides easy to follow. It has two threads, as one that reads has to answer the other side while the program
  sends.
- **A lost connection is no fault.** Every laptop that is closed would be one. `read()` is `null`, and `status` says
  more.
- **Pages from elsewhere are refused,** which other servers leave to the program, and which most forget.
- **HTTP/2 is left to a server in front,** such as Caddy. Between that and Ghost there is nothing to gain from it, and
  it is as much code as all the rest together.
- **Left for later,** and possible without breaking anything: names for routes, sessions and bodies of requests in
  pieces. The first two belong to the framework (D28).

**Other programs** are `ghost:process`, which SPEC §9.11 has the rules of. What was decided on the way:

- **Arguments are a list,** and a line for a shell has a function of its own, `shell()`. So nothing that somebody has
  written becomes a command by accident.
- **Nothing outlives its program.** Whoever stops the promise stops the other program, and what still runs at the end
  is stopped as well.
- **`console.error()` and `console.warn()` go to standard error.** This breaks whoever reads them from standard output.
- **`os` has `env`, `folder`, `home` and `temp`,** without which few tools can be written.

### Programs in the terminal

`ghost:terminal` covers what Charm's packages do for Go, in one module with one
way of doing things. Three sizes of it, each built from the one before:

```ghost
import { App, Box, Column, choose, run, style } from "ghost:terminal";

const Title = style({ color: "pink", bold: true });

// Something nice to print.
console.log(<Box border="rounded" padding={1}><Title>Saved</Title></Box>);

// A question.
const level = await choose("How hard?", ["Easy", "Normal", "Hard"]);

// A whole program.
class Counter extends App {
    count = 0;

    key(key) {
        if (key == "up") { this.count++; }
        if (key == "q") { this.quit(this.count); }
    }

    view() {
        return (
            <Column>
                <Title>Counter</Title>
                {this.count}
            </Column>
        );
    }
}

const count = await run(new Counter());
```

| Part | What is in it | Charm's own |
|---|---|---|
| **Drawing** | Styles, borders, padding, `<Row>`, `<Column>`, `<Box>`, tables, lists, trees, Markdown, coloured code, small charts | Lip Gloss, Glamour, ntcharts |
| **Questions** | `ask`, `confirm`, `choose`, `progress` and a spinner around work | Huh, Gum |
| **Programs** | `App`, keys, mouse, pasting, size changes, timers, the whole screen or a few lines of it | Bubble Tea |
| **Ready-made parts** | Text field and area, list with search, table, scrolling, tabs, file picker, key help | Bubbles |
| **Motion** | Values that ease or spring to where they are going | Harmonica |
| **Commands** | Commands, options and the page of help for them | Cobra, Fang |

**Commands are built:** `docs/commands.md` is the page. A command is one line, as in Laravel's Artisan, because a line
can be read as what somebody will type: `add {text} {--tag=misc}`. The function gets a map and takes it apart, and
`ghost` itself reads its command line with the same code (`commands.rs`), so its own help looks like that of any
program in Ghost.

**Drawing is built:** `docs/terminal.md` is the page. What was decided on the way:

- **Everything is a string.** A block that is drawn has its styles in it as escape
  sequences, and what puts blocks together reads them again (`styled.rs`). So blocks need no
  type of their own, go into each other in any order, and work wherever a string does.
- **Colour is left out where a text is made,** and not where it is printed. A program does
  the same in a file, a pipe and a test, without having to ask.
- **An option that is misspelled is an error,** and so is a colour that there is not.
- **`null` is left out of a row or a column,** so a part can be there or not.
- **`bullets` and not `list`,** because a program has variables with that name.
- **Lines are dim** unless they are given a colour, so what they are around stands out.
- **One definition for letters and layout.** `style()` takes padding, margin, borders and sizes too,
  and `<Box>` is short for the usual one. A definition is a map, so it is kept, named and extended with
  `{ ...button, color: "red" }`, and needs no methods to copy or inherit. `color` is always that of
  the text, and `borderColor` that of the line. `examples/gloss.gs` is the example of Lip Gloss.
- **Colours are mixed in Oklab,** because halfway between two amounts of light looks nothing like it.
- **Not now:** links that can be clicked.
- **Tried on Charm's own examples:** `examples/terminal` has those of Lip Gloss and Bubble Tea, written
  in Ghost, and its README says which are not. What was missing for them is there now, such as a style for
  each cell of a table, `isDark`, `pixels()`, `app.window()` and `app.suspend()`.

**Questions and programs are built** too: `docs/apps.md` is the page. What was decided:

- **Programs came before questions,** because a question is an `App`, written in Ghost
  (`questions.gs`), and so is the line that is edited in it.
- **No `search`:** `choose` leaves what fits what is written, however long the list is.
- **No form:** questions one after the other are one, and `if` decides which are asked.
- **`progress` is a generator,** so it goes around what a loop goes through. A loop that is left
  with `break` can't tell it, and its bar stays until the program ends.
- **`simulate` takes a function too,** so what asks questions can be tested like an app.
- **One listener thread** reads the keys, and only while an app runs.

**Ready-made parts and motion are built** too: `docs/parts.md` is the page, and `examples/gallery.gs`
shows them all. What was decided:

- **Each part is an `App`** with the same `key()`, `mouse()` and `view()`, and nothing else to learn. The
  keys of a part are fixed: an app that wants others passes on other keys.
- **What moves is a function of the time,** and says in `view()` when it will look different. So nothing
  has to be started, stopped or told about ticks.
- **`choose` is a `List`** with a question above it, and `spin` has a `Spinner`.

How apps work:

- **An `App` keeps what it knows in its fields and says how that looks in
  `view()`.** Nothing else draws. The screen is compared with the last one and only
  what changed is written, so there is no flicker.
- **What takes time is `await`ed,** and the program goes on answering keys.
- **A part is an `App` too,** so parts go inside parts.
- **Without a terminal** the same program prints plain text, and a question reads a
  line. Colours are lowered to what the terminal can show, and `NO_COLOR` holds.
- **A test can press keys and read the screen** without a terminal.
- **A crash gives the terminal back first,** then prints its report.
- **Our own code.** `keyboard.rs` reads keys, `screen.rs` writes what changed and `tty.rs` asks
  the system. The prompt of `ghost-cli` still has its own, and should move onto these.

It needs classes and `await`, so it is the first module after them.

### Tags

Markup as part of the language, as JSX is in React, for whatever is made of pieces inside
pieces: what a terminal shows, web pages, and later the windows of desktop programs.
**The language and the terminal are built:** `docs/tags.md` is the page and SPEC §8.13 has the
rules. Web pages come with `http`.

```ghost
import { Column, Row, bars, style } from "ghost:terminal";

const Panel = style({ border: "rounded", padding: [0, 1] });
const Title = style({ color: "pink", bold: true });

function Kills({ kills, width = 24 }) {
    return (
        <Panel title="Kills">{bars(kills, { width })}</Panel>
    );
}

console.log(
    <Row gap={2} align="center">
        <Panel>
            <Title>{player.name}</Title>
            {if (player.isHurt) { "Needs rest" }}
        </Panel>
        <Kills kills={kills} />
    </Row>
);
```

**Why.** What nests deeply reads better if its options come first and each end says what it
ends. In `row([ … ], { gap: 2 })`, as it was, the gap is far from the word it belongs to. Everybody who
has written a web page can read tags, and so can every agent. One way of writing then serves the
terminal, the web and the desktop.

**A tag is a call.** `<Panel title="Kills">a{b}</Panel>` is
`Panel({ title: "Kills", children: ["a", b] })`. That is the whole of it: there is no element, no
tree and no library behind it that the language would have to know.

- **What comes out is up to the function.** In the terminal it is text, as everything there
  is. On a page it is `Html`. For a window it would be whatever that library draws.
- **Whoever can write a function can write a tag.** Its attributes are taken apart in its
  parameters, with their defaults, as any map is. Nothing has to be declared or registered.
- **What `style()` gives is both:** `title("Ada")` and `<Title>Ada</Title>`.
- **What keeps something is not a tag.** A list knows which item is chosen, and so has to be the same
  one in every picture. It is made once, in a field of the `App`, and put in place as a value:
  `<Column>{this.list}</Column>`. A tag with the name of a class is reported, with that as the
  help. React needs hooks because it has no such place. Ghost
  has classes.

**What can be written.**

| Written | Means |
|---|---|
| `<Row>…</Row>`, `<Rule />` | A name with a capital is the function in scope. `<ui.Row>` is one of a module |
| `<p>…</p>` | A small letter is an element of HTML, as in JSX. Below |
| `gap={2}`, `title="Kills"`, `isOpen` | A value, a text, and `true` |
| `{...look}` | All that a map has. The later one counts, as in a map |
| `class`, `for`, `data-id` | Any word is an attribute, as any word is a key |
| `{value}` | Any expression. `null` is nothing, and the items of a list are children by themselves |
| `{if (a) { <b>x</b> }}` | `if` gives a value already, and `null` without `else`. `and` does not choose, as everywhere |
| `{items.map(item => <Item item={item} />)}` | One for each |
| `<>…</>` | A few without a tag around them, which is a list |
| `{// a remark}` | Nothing. The `}` is on the next line |
| `Fish & chips`, `don't` | Text is text: no quotes, no escapes but `{"{"}` for a brace |

Text over several lines is joined by a space, and what only sets lines in is left out, as in JSX.

**A tag that is given back stands in brackets:** `return ( <Row>…</Row> );`, so that it begins on a line
of its own, set in like everything in it, and one can see where it ends. That goes for `return` always
and for `=>` if the tag takes up several lines; `item => <li>{item}</li>` is fine. React leaves it to habit
for `return`. Here it is a rule, with a report that shows the brackets.

**What it means for the rest of the language.**

- **There is one kind of file,** `.gs`, and no `.gsx`. TypeScript needs `.tsx` because `<T>x` was
  something else there before. Here nothing has to be told apart, and a second ending would mean
  renaming a file for its first tag, and two rules for what an import looks for.
- **No program changes.** `<` can't begin an expression today, so wherever it does it is a tag.
  The `<…>` of a type (*Types*) only stands where a type does, and no function has any, which is what
  makes this hard in TypeScript.
- **An attribute that a function doesn't take is a fault,** with a suggestion, when the tag is run and
  in `ghost check`. A function says what it takes by taking its parameter apart, and `...rest` in a
  pattern, which came with tags, says that it takes anything. A missing one is `null`, as in any map:
  whether that is a mistake only the function knows.
- **Reports** name the tag that was never closed and where it began, not the end of the file.
- **`ghost fmt`** treats a tag as it does brackets: what is in it is set in by a level, and where a
  line ends stays the author's.

**Where it is.**

| Where | What |
|---|---|
| `scanner.rs` | The token before a `<` settles whether it begins a tag. Text between tags is read as text, on the stack that templates already use. `format.rs`, `highlight.rs` and `reload.rs` read tokens without a parser, so it can't be left to that |
| `parser/tag.rs`, `tree.rs` | A tag is an `ExprKind::Call` that `is_tag`, so whatever knows calls knows tags. What is between its ends is an `ExprKind::Children` |
| `compiler/`, `machine/tag.rs` | `Op::Children` puts the list together, and `Op::Tag` before the call looks at the attributes once for each function that it meets |
| `machine/check.rs` | The same faults, without running |
| `format.rs`, `highlight.rs` | Tags and the text in them |
| Outside this repository | The colours of the documentation site and of editors |

**The terminal** has `Row`, `Column`, `Box`, `Overlay` and `Text` as tags, and `row()`, `column()`, `box()` and
`overlay()` are gone: one thing has one spelling (D15). The attributes of `Box` are the options of `style()`, so a
look is given on the spot, `<Box border="rounded" padding={1}>`, or kept under a name. What makes something
of a value stays a function: `table(rows)`, `bars(…)`, `markdown(…)`, `wrap(…)`. An `App` that is a child
draws itself, without `.view()`.

**Web pages** are the best reason for tags, because HTML is made of nothing else. This is built, and
needs no import:

```ghost
Route.get("/towers", () => (
    <Page title="Towers">
        <ul class="towers">
            {Tower.all().map(tower => <li>{tower.name}</li>)}
        </ul>
    </Page>
));
```

- **What is put in is escaped,** so a name with `<script>` in it is only a strange name. `Html` is a type
  of its own, and only that goes in as it is. `new Html(text)` makes one of a text that the program vouches for.
- **A tag that HTML does not have is a fault,** but for those with a `-`, which a page can make itself.
- **What never changes is one piece of text** when it is compiled, so a page costs about what a
  template does.
- **It takes the place of a template language** such as Blade: a layout is a function with
  `children`, and there is nothing to learn that the rest of Ghost does not have.

**Desktop programs** (*Rune*) are what tags pay off most for, and Rune works the same way
already. A view is a plain function that gives back elements, what a program knows is in one
place, a handler changes it, and there are no hooks. It runs panels written in JSX itself. So an `App`
for a window can be what an `App` for the terminal is:

```ghost
import { App, Button, Column, Text, run } from "ghost:window";

class Counter extends App {
    count = 0;

    view() {
        return (
            <Column gap={12} align="center">
                <Text size={28}>{this.count}</Text>
                <Button onClick={() => this.count++}>Add one</Button>
            </Column>
        );
    }
}

await run(new Counter(), { title: "Counter", width: 320, height: 200 });
```

Rune finds the focus, the scrolling and the motion of a piece again by a `key`, which the rows of a list
need. To the language that is an attribute like any other: only `ghost:window` knows it. These modules
belong to the desktop program and not to `ghost`, as Rune itself does.

**Lumen** draws by calls, many thousand in a frame, and stays that way. Menus and what is shown above a
game could use tags.

**What it costs.** A call with a map for its attributes and a list for its children takes 0.15 to 0.2 µs,
so a picture of a thousand tags takes 0.2 ms. A function whose parameters take the attributes apart
does not need the map, and can be called without one later, if that is ever worth it.

**Left out:** elements as values, hooks, contexts, and tags for classes. Each can be added once
something needs it.

**Settled by trying** it on `examples/gloss.gs` and five apps, which were written both ways and drew the same:

1. **What stands beside and what below?** A text and what touches it are one line, and all else stands
   below each other. So `Hello <Bold>Ada</Bold>!` is one line, and two boxes in a panel are two things.
2. **Do attributes have types?** No. `{ title: string }` in a pattern gives `title` another name, and that a
   misspelled one is found was what mattered most.
3. **Is a click for the terminal too?** Not now. An app gets the place of a click from `mouse()`, and nothing in
   the language has to change for `onClick` to come later.

| Step | Work | Done when |
|---|---|---|
| **1. Try it** *(done, but for Rune, where Lumen's port will show it)* | The language part, and `Row`, `Column` and `Box`, without documents. `examples/gloss.gs` and five of the apps are written both ways and put side by side. The counter above and a list that can be edited run on Rune without a window, as pictures, so that tags are not made for the terminal alone. | The three questions have answers. **This is where it can still be dropped**: if the programs don't read better, it is. |
| **2. The language** *(done)* | Reports, `fmt`, `check`, the prompt, changing a program while it runs. SPEC, cases and a page. | Every rule has a case. Damaged programs with tags neither panic nor hang. Programs without tags are as fast as before. |
| **3. The terminal** *(done)* | The tags, apps as children, all examples and pages. | Every example draws what it drew before. |
| **4. The web** *(done)* | Elements of HTML, together with the new `http`. | A page with a thousand rows costs at most half as much again as the same template. It costs a little less, and a fifth more with a function for each row. Nothing that is put in gets out unescaped, tried with damaged input. |

### Classes

D13. Go stays as it is, so everything here is Rust only.

```ghost
interface Drawable { draw(canvas); }

abstract class Shape implements Drawable {
    static count = 0;

    constructor(public x = 0, public y = 0) { Shape.count++; }

    area(); // no body: a subclass provides it
}

export class Rect extends Shape {
    static square(size) { return new Rect(0, 0, size, size); }

    constructor(x, y, private w, private h) { super(x, y); }

    get width() { return this.w; }
    set width(value) { this.w = math.max(0, value); }

    area() { return this.w * this.h; }
    draw(canvas) { canvas.fill(this.x, this.y, this.w, this.h); }
}

Rect.square(10) is Drawable; // true
```

- **Everything in a class is public unless it says `private`.** `public` can be
  written where it is already true. There is no `protected`; it can be added
  later without breaking anything.
- **A private member can be used by the code of the class or trait that declares
  it,** on any instance, and nowhere else: not by a subclass, and not through a
  map-like access. A subclass that declares a member of the same name is a fault,
  as in TypeScript, so a name in one object always means one thing.
- **`static` members belong to the class** and are reached through it, as
  `Rect.square(10)`, or through `this` inside a static method. A subclass inherits them. A
  static field has one value, held by the class that declared it, and is worked
  out once, in order, when the class is declared.
- **A method without a body is required.** Interfaces hold nothing else;
  abstract classes and traits may have some. A class that is not abstract and
  leaves one out is a fault where the class is declared, naming all that are
  missing and where each comes from. `new` on an abstract class is a fault.
- **`implements` takes several interfaces, and an interface may extend others.**
  The check covers the names and how many arguments each method can take.
- **`value is Type`** is true for the class of an instance, its superclasses, its
  traits and the interfaces they implement. It goes by what was declared, not by
  which methods happen to exist, and is `false` for any other value.
- **`get` and `set` run on a plain read or assignment.** One name may have both.
  With only `get`, assigning is a fault. This replaces the rule in SPEC §7 that a
  getter and its setter need different names.
- **`readonly` fields** can be assigned by the field's own value and by the
  constructor of the class that declares them.
- **A parameter of the constructor marked `public`, `private` or `readonly`**
  declares that field, and sets it before the body runs.
- **An instance has the fields its class declares.** A field is declared in the
  body, by a marked parameter, or by a plain `this.name = …` in the constructor. Reading
  or assigning any other is a property fault, with the nearest name suggested.
  Programs that hang extra fields on an instance use a map.
- **`toString()` is used wherever a value becomes text:** printing, templates and
  `join`.
- **The new words are only words where they can mean something.** `get`, `static`
  and the rest stay usable as names, as `export` did.

**Cost.** What a member is, and who may use it, is settled when a place in the
program first meets a class, and remembered there with the rest, so a plain
field stays one comparison and one load. A getter is a call. With no fields
appearing later, a class has one layout for its whole life, which machine code
can rely on.

**Built.** What building it settled:

- An instance has all its fields from the start, `null` until something sets them,
  so making one is a copy and the machine never asks whether a field is there.
- "The code of the class" is what stands between its braces, whatever function it
  is in, and text that such code gives to `ghost.execute()`.
- A public member cannot become private in a subclass, and a field cannot become a
  getter or the other way round. A getter alone can be replaced, and its setter
  stays.
- `this.name += 1` in a constructor does not declare a field, as nothing would have
  been there to add to.
- A method has to be content with as many arguments as an interface names. Taking
  fewer is fine, as it is in a call.
- Traits have no static members: it would not be clear whether two classes that use
  one share them.
- Two inherited members that clash are a type error now, since they are found when
  the class is made. In one body it is still a syntax error.
- `super(...)` calls the parent's constructor, as in TypeScript. It is short for
  `super.constructor(...)`, which older programs use and which still works. A parent
  without a constructor has nothing to do, so giving it one or taking it away does
  not break its subclasses.
- `instanceof`, `protected` and words that mean nothing before a member are
  recognised, and the report says what to write. `!x is Y` is rejected, because it
  would ask what `!x` is.
- `docs/classes.md` is the page for the documentation site.

**Not included.** Several superclasses, since traits cover that. Computed
fields that are remembered and update themselves wait for desktop interfaces:
they have to notice `this.items.push(x)` as well as `this.items = …`.

### Types

*Done.* D24. The code is in `parser/types.rs`, `compiler/types.rs`, `machine/types.rs` and
`machine/check/types.rs`, and `docs/types.md` is the page.

```ghost
class Tower {
    private target: Enemy? = null;

    constructor(readonly range: number, private shots: list = []) { }

    aim(enemy: Enemy): boolean {
        if (enemy.distance > this.range) { return false; }
        this.target = enemy;
        return true;
    }
}

function label(value: number | string, format: function? = null): string { … }
```

- **Types are optional,** one by one. What has none takes any value.
- **They are written where values pass from one part of a program to another:**
  parameters, what a function gives back, and fields.
- **Variables can have them as well.** They were left out at first, as their value is in plain sight. But one
  that begins as `null` or `[]` says nothing, and a function inside can change it far from there. The
  type of a variable is checked where it is assigned, in an instruction of its own (`Op::ExpectHere`), and left out
  where the compiler is sure. Parameters are only checked by the call: to hold them to their type
  afterwards would break programs of 1.0.
- **They are checked while the program runs,** when a function is called, when it
  returns, and when a field is assigned. A wrong value is a type error that points at
  the call and at the type it breaks.
- **Nothing is converted.** `"5"` is not a `number`. PHP does convert unless told not
  to, and that is the part of its types not to copy.
- **The names are those there are already:** what `type()` answers, such as `number`,
  `string`, `boolean`, `list`, `map` and `function`, and classes, traits, interfaces
  and enums, as `is` takes them. There is one `number`, not two.
- **`Enemy?` takes `null` as well,** and `number | string` takes either. Without the
  `?` a value cannot be `null`, not even as the default.
- **A type fits what it stands for in a parent or an interface:** a method may take
  more than was promised and give back less, but not the other way round.
- **Types with parts look at everything in a value,** each time. That was the reason to have none, and it is
  still what they cost: `list<number>` for a list of a million is slow, and `list` is there for that.
  A list that remembers its type would have to be checked by everything that puts something
  in it, in programs without types too.
- **Exact values** (`"easy" | "hard"`) are for a few words that a function takes, which an enum is
  too much for.
- **`type` names a type.** It is a `Body` with `Sort::Type`, so that it is found, exported and reloaded as
  a class is. What it stands for is in a function that is never called, as the types of fields are.
- **No types of functions that say more than `function`,** such as `(number) => string`. While a program runs, all that
  could be checked is that it is a function: what it takes and gives back only shows when it is called. The
  rest would be a promise that nobody keeps.
- **No types that take types,** as in `type Box<T>`. They are for a checker that knows everything, which
  `ghost check` is not.
- **`ghost check` uses them** to find mistakes without running the program. It reports
  only what is certain, so it never stands in the way of code that works.

**Cost.** Nothing where there is no type. Where there is, one comparison for a kind of
value, and one for a class that was met there before. Fields and parameters whose type
is known save the machine code of a later phase that check. It is measured before
the syntax is settled: a benchmark with types everywhere may not be more than 5% slower.

*Measured* with types on everything: `entities` and `particles` run 2% more instructions and
`calls` 8%, with no difference in time that can be told from noise. Checking a class costs
about 2 ns, which shows where a program does little else: one that only makes small objects
and hands them on takes a quarter longer.

**Types that can be read** (D22). A module, `ghost:reflect`, answers what a class
declares: its members, and the names, types and defaults of parameters. With
`constructor(private mailer: Mailer)` that is what a container needs to make a `Users`
with a `Mailer` by itself, and one is then a few lines in a program or a package. *Done:*
`a-container` in `conformance/cases/reflect.cases` is one. A container looks things up by
class, so classes, traits, interfaces and enums can now be the keys of a map, and are shown
with their names.

### Performance

Measured on the review machine, best of three, whole process:

| Program | Go Ghost | Lua 5.4 | Ghost is slower by |
|---|---|---|---|
| Function calls: `fib(30)` | 1.62 s | 0.064 s | 25× |
| Entities: 1,000 objects updated for 200 frames | 0.25 s | 0.024 s | 10× |
| Allocation: 500,000 small objects | 0.59 s | 0.110 s | 5× |
| Library calls: `math.sin`, a million times | 0.61 s | 0.032 s | 19× |
| Tile grid: 600,000 indexed reads | 0.30 s | 0.013 s | 24× |

Updating 1,000 simple entities costs about 1.3 ms of a 16.7 ms frame before
anything is drawn. Lua is the yardstick because it is the usual scripting
language in games.

**Targets.** No program above slower than twice Lua's time, which is 2.7 to 12
times faster than today. No collection pause over 1 ms with 100,000 live
objects. The Phase 0 prototype met both (see *Memory*), but it left work out, so
they were targets until the real machine was measured. It meets both.

What the design does to reach them:

- **Values are 16 bytes and copied, never allocated,** for numbers, booleans and
  null. Packing into 8 bytes would mean giving up exact 64-bit integers.
- **A class knows its fields.** Every instance of it has the same ones in the same
  order, so `this.x` becomes an indexed read, cached where it is used. Method
  lookups are cached the same way.
- **Arithmetic specialises itself.** An addition that has seen two decimals
  runs the decimal form first and falls back if that stops being true.
- **Library calls do not allocate.** Arguments are a slice of registers, and
  `math.sin` or `canvas.rectangle` is looked up once per use, not per call.
- **Looping over a range makes no list,** so `for (i in 0 .. n)` costs the same
  as a counting loop.
- **A string that grows is not copied each time.** `text += more` used to copy all of
  `text`, so building a page letter by letter took longer the longer it got. Strings of up to
  24 bytes are kept in the object itself. A longer one that comes from joining two has room
  to spare behind it, which the next one that is joined to it writes in, and both share. Each
  string remembers whether all of it is plain ASCII, where a letter is found without
  counting (`text.rs`).
- **A small map that is written out is made in one step.** `{ x: 1, y: 2 }` puts its values
  in registers, and one instruction makes the map of them, whose names were compared when it
  was compiled. It takes half as long as adding them one after another.
- **Arithmetic on lists is a loop for each operator.** Numbers and plain lists of one length, and
  the rows of a matrix, are gone through at once. Everything else, and everything that fails,
  takes the general way, which has the reports (`broadcast.rs`).
- **`math.dot()` works on a few rows and columns at once** (`library/math/product.rs`), so the sums
  stay in registers, and with AVX2 where there is one. It adds in the same order either way, and
  never multiplies and adds in one step, so an answer is the same to the last bit on every computer.
- **`[a, b] = [b, a]` makes no list.** The values go from register to register.
- **The host schedules collection.** Lumen calls `ghost.collect_for(budget)`
  after drawing.
- **`unsafe` is confined** to the machine, value and collector modules, and
  those are tested under Miri. Everything else forbids it.

- **Loops start where the processor likes them.** The machine comes back to one
  short piece of code for every instruction, and benchmarks went up or down by 12%
  with whatever address it happened to have, while executing the same
  instructions. `.cargo/config.toml` aligns loops to 64 bytes, which ended that. It
  holds for what is built in this repository, so for what we release; a program
  that embeds Ghost has to ask for it itself.

Left for after 1.0: a built-in 2D vector, since `[x, y]` arithmetic allocates a
list each time.

Speed is checked from Phase 2a, not at the end. `benchmarks/` holds the
programs above plus a particle system, collision checks and HUD text, and a change that slows one by more than 10% needs a reason.

The real machine so far, best of 15, whole process. All eight meet the target:

| Program | Rust | Lua 5.4 | |
|---|---|---|---|
| `allocation` | 32 ms | 59 ms | 66 ms before anything was reclaimed |
| `calls` | 44 ms | 43 ms | |
| `collisions` | 15 ms | 12 ms | 26 ms until each use of a name remembered where a map had it |
| `entities` | 18 ms | 18 ms | |
| `grid` | 12 ms | 9 ms | |
| `native` | 29 ms | 24 ms | |
| `particles` | 55 ms | 82 ms | |
| `text` | 28 ms | 34 ms | |

What its collector costs over the 300 frames of each workload in `benchmarks/pauses/`: the
time of a whole frame, with a collector that sees to itself and with a host that gives it
half a millisecond after each frame.

| Workload | Usual frame | Worst frame | Worst, with a host | Memory | If nothing is reclaimed |
|---|---|---|---|---|---|
| `scene`: 100,000 nodes with parent links | 0.36 ms | 2.0 ms | 1.6 ms | 33 MB | 135 MB |
| `level`: the same, all dropped at once | 0.10 ms | 0.4 ms | 0.2 ms | 29 MB | 50 MB |
| `big-list`: one list of 100,000 | 0.05 ms | 0.4 ms | 0.1 ms | 24 MB | 28 MB |
| `closures`: 50,000 callbacks | 0.20 ms | 0.6 ms | 0.3 ms | 22 MB | 58 MB |

These used to be the longest single pauses, all below 0.4 ms. That hid something: as a round
began, all that had been allocated since the last one counted as work that was due, so the
steps came one right after another until the round was over. In `scene` that was a frame of
20 ms every 46 frames. What a round is for is not what it has to catch up with, and a test in
`heap.rs` holds it to that.

### Machine code

The bytecode machine runs everything first. What runs often is turned into machine code while
the program goes on. That is the feature `machine-code` of `ghost-lang`, which is on unless a host
leaves it out, and it only exists where there is a processor for it: `x86_64` and `aarch64`.
Everywhere else, and on phones and consoles that forbid generated code, the bytecode machine runs
all of it, with the same answers.

The plan was to begin with *plain* code, which assumes nothing about types, and to go on to
*learned* code only if games needed it. It went to learned code at once, because the prototype
had shown where the time goes: plain code still asks each value what it is, so a loop over numbers
stays several times slower than in Node. What was feared about learned code is that its assumptions
can fail. So one rule holds all of it together:

> **Machine code never decides anything the interpreter wouldn't.** Where something is not as it
> was when it was watched, it puts all it knows back into the registers of the call, and the
> interpreter goes on with that very instruction.

A report, a fault that is caught, and a class that is seen for the first time all take that way.
There is no second place that knows what `+` means or how a mistake is worded.

How it goes (`machine/code.rs` and the folder beside it):

1. **Counting.** Each chunk counts its calls and the rounds of its loops. After 1200 it is looked
   into.
2. **Watching** (`seen.rs`). For 24 more rounds the interpreter notes which kinds of value each
   instruction gives, and which classes and functions it meets.
3. **Planning** (`make.rs`, `make/steps.rs`). The function, or one of its loops, is gone through
   from there. For each register it is known at each point what can be in it, and whether it is in
   memory or in a register of the processor. Numbers in a loop never touch memory. What is only
   assumed is checked once, where it comes from.
4. **Compiling** (`worker.rs`) is done by Cranelift, on a thread of its own, because it takes
   milliseconds for a long function and a game would stand still. The program goes on in the
   interpreter and changes over once the code is there.
5. **Giving up.** Code that has to leave to the interpreter more than a few times is made again with
   what was learned. After the seventh time it is left as it is.

What keeps it right:

- **A value that could be collected is written to its register** before anything that collects.
  Collection only happens between instructions, so what allocates needn't care.
- **What a class, a function or a constant was when the code was made is held** for as long as the
  code is there, so an address in it can't become another object's.
- **`Interpreter::reload` makes chunks forget their code** together with their inline caches.
- **Calls between machine code use the machine's own stack**, up to 320 KB of it. Deeper ones go on in
  the interpreter, so a program may call itself exactly as deep as before.
- **If the system refuses to run it**, as a Mac may do with a signed program, it is turned off.

What a real game showed: a battle in Lumen's `examples/70_rts` was only a sixth faster with machine
code than without. Its code asked for help in Rust some 40,000 times in a frame, and more than half
of that was for methods of numbers. So three things that games are full of no longer do:

- **Methods of numbers.** `floor()`, `ceil()`, `round()`, `abs()` and `clamp()` are a few
  instructions in place. The others are called without being looked up. What would be a fault, or is
  too large to be a whole number, is left to the interpreter as ever.
- **Getters** are called like methods, for up to four classes at one place, where some of them may
  have a plain field of that name.
- **`%`** where some of the numbers are whole and others are decimals has code for both, as `+`, `-`
  and `*` have.

`GHOST_MACHINE_CODE=off` runs a program without, and `eager` makes code of everything the first time
that it runs, which finds the most mistakes. `make suite-all` runs the suite in all three ways.
In a build with debug assertions, `GHOST_TELL_WHY=1` tells what is compiled and `GHOST_SHOW_CODE=1`
shows it.

*A time table is below, under* Compared with others.

Things that were done along the way, and help with or without machine code:

- **Objects come out of a pool** (`heap/pool.rs`): lists of free pieces, one for each size, instead of
  the system's `malloc`. The fields of an instance are behind it in the same piece.
- **Callbacks** such as the ones of `map` and `sort` are called without setting up the machine
  each time.
- **Strings are hashed by eight bytes at a time**, with a key that each process chooses, so nobody can
  prepare names that all meet in one place of a map.
- **`sort()` without a function** looks once whether all are numbers or all strings.
- **`json.decode()`** guesses that an object has the same names as the last one, which is nearly
  always right in a list of records.

Worth trying later, and not promised: compiling a game's functions ahead of time in
`lumen package`, which would also reach platforms that forbid generating code at run time.

What was tried on the Phase 0 prototype, before any of this, with the time in the function alone:

| Program | Bytecode | Plain | Learned |
|---|---|---|---|
| `fib(30)` | 29 ms | 10 ms | 7 ms |
| Tile grid | 6.6 ms | 2.1 ms | 1.4 ms |
| Entities | 6.5 ms | 2.1 to 2.5 ms | 1.1 to 1.5 ms |

### Compared with others

Whole processes, in milliseconds, best of five, with PHP 8.3, Node 22 and LuaJIT 2.1 on a 4-core
Linux virtual machine. `benchmarks/long` has the programs, and `ghost-bench --long` runs them:

| Program | Ghost before | Ghost now | Lua 5.4 | LuaJIT | PHP 8 | PHP with its JIT | Node |
|---|---|---|---|---|---|---|---|
| `allocation` | 359 | **95** | 756 | 8.5 | 296 | 203 | 39 |
| `callbacks` | 145 | **76** | 103 | 23 | 120 | 124 | 56 |
| `calls` | 549 | **162** | 554 | 86 | 386 | 172 | 113 |
| `closures` | 76 | **32** | 61 | 11 | 80 | 60 | 35 |
| `collisions` | 340 | **63** | 273 | 19 | 281 | 227 | 49 |
| `entities` | 399 | **50** | 393 | 36 | 242 | 89 | 45 |
| `grid` | 225 | **42** | 182 | 32 | 157 | 68 | 46 |
| `jsons` | 181 | **134** | – | – | 122 | 138 | 104 |
| `mandel` | 219 | **31** | 245 | 22 | 281 | 111 | 52 |
| `native` | 354 | **105** | 286 | 93 | 210 | 150 | 144 |
| `nbody` | 400 | **41** | 389 | 34 | 370 | 107 | 49 |
| `particles` | 719 | **144** | 1033 | 300 | 483 | 235 | 111 |
| `sieve` | 344 | **104** | 189 | 68 | 237 | 159 | 159 |
| `sorting` | 542 | **271** | 440 | 331 | 985 | 768 | 330 |
| `strings` | 893 | **641** | – | – | 1092 | 1079 | 1947 |
| `text` | 264 | **158** | 400 | 144 | 99 | 105 | 61 |
| `words` | 110 | **61** | 55 | 38 | 35 | 48 | 74 |

Ghost is about three times as fast as it was, and as Lua 5.4. It is ahead of PHP with its JIT nearly
everywhere but with strings. A program that is over in a few hundredths of a second is done
before Node has started, which takes 27 ms of each time above, against 4 ms for Ghost. Once
Node runs, it is still ahead: by two to three times where a program mostly calls small functions
or works with instances, by four to seven with short strings and with objects that are dropped at once.
With loops over numbers and lists, sorting and the standard library both are about even, and Ghost is
ahead on long strings.

Where the rest is:

- **`allocation`.** Node and LuaJIT see that an object never leaves the loop, and don't make it at all.
- **`calls` and `callbacks`.** Both put a small function into the one that calls it. Ghost calls it.
- **`text` and `words`.** A short string is an object with a count and a hash of its own here, and
  Node joins two strings by noting that they belong together.

The first two are the same piece of work: putting one function into another while planning. That would be
the next thing to do.

### Memory

Phase 0 built a cut-down register machine twice, with an incremental tracing
collector and with reference counts plus a trial-deletion cycle collector.
Everything else was the same code. It had calls, closures, lists, instances,
strings and one native object. It had no call traces, no checks for unset
names, no imports and few methods, so expect the real machine to be slower.

Whole-process times, best of five:

| Program | Tracing | Counting | Lua 5.4 |
|---|---|---|---|
| `allocation` | 37 ms | 39 ms | 81 ms |
| `calls` | 66 ms | 97 ms | 55 ms |
| `collisions` | 25 ms | 37 ms | 16 ms |
| `entities` | 25 ms | 32 ms | 22 ms |
| `grid` | 20 ms | 24 ms | 12 ms |
| `native` | 36 ms | 51 ms | 34 ms |
| `particles` | 92 ms | 95 ms | 111 ms |
| `text` | 26 ms | 25 ms | 43 ms |

Worst collector pause over 300 frames, median of three runs, with the
workloads in `benchmarks/pauses/`:

| Workload | Tracing, paced by allocation | Tracing, 0.5 ms per frame from the host | Counting |
|---|---|---|---|
| `scene`: 100,000 nodes with parent links | 0.42 ms | 0.54 ms | 7.5 ms |
| `level`: the same, all dropped at once | 0.23 ms | 0.53 ms | 11.2 ms |
| `big-list`: one list of 100,000 | 0.12 ms | 0.50 ms | 5.9 ms |
| `closures`: 50,000 callbacks | 0.16 ms | 0.53 ms | 2.3 ms |

Collecting cycles less often made counting's worst pause longer, not shorter.
Never collecting them removed the pauses, but `scene` then leaked 80 MB in 300
frames. Dropping 100,000 nodes without cycles still took 2.7 ms, because
counting frees everything at once.

What the prototype settled for the real collector, which is in `heap.rs`:

- **Mark from a snapshot.** Overwriting or removing a reference marks the old
  value, and new objects start out marked. The only step that cannot be split
  is scanning the registers at the start.
- **A list remembers how far it has been scanned.** `removeAt` moves elements
  past that point. Rescanning the list instead stalled a frame for 2 ms.
- **Pace by what survived the last cycle,** not by what is allocated.
- **Test with a collector that never rests and poisons what it frees.** The first
  version of that test passed with the write barrier deleted. The case
  `values-held-while-memory-is-reclaimed` fails when the barrier is missing from a
  field write, an index write, a captured variable, `pop` or `removeAt`. The
  feature `stress` builds such a collector, and CI runs the suite with it. The
  cases in `memory.cases` and the tests in `heap.rs` were checked by breaking
  the collector in 26 ways, one at a time.
- **Names and constants are never freed.** Neither is anything of the library, so
  a round only looks at what the program made.
- **Native resources need an explicit release.** Tracing frees them late, so a
  host object that holds a texture or a file needs a way to let go of it now.

### Host API

`crates/ghost-lang/src/host.rs`, and `docs/embedding.md` is its page.

```rust
let image = Class::<Image>::new("Image", "an image")
    .made_by(1, |call| Image::load(call.string(0)?))
    .method("draw", 2, |image, call| { /* … */ })
    .property("width", |image, _| Ok(image.width.into()));

let mut ghost = Interpreter::new(std::io::stdout());
ghost.add_module("lumen", Module::new("image").class(image));
ghost.run("main.gs", &text)?;
ghost.call("update", &[dt.into()])?;
```

- **An instance is any Rust value, and there is no trait to implement.** Methods are
  closures, so what they share with the host is what they captured. The outline had a
  `NativeObject` trait, the counterpart of Go's `Object`. Every host object would have
  repeated the dispatch and the check of arguments by hand, as Lumen's did in Go.
- **Values are copied on the way in and out**, so that nothing outside the machine can
  point into its heap. What can't be copied is a `Kept`, which the collector treats as
  in use until the host drops it.
- **Arguments are read by one set of methods**, with the wording of the library's own.
- **Faults are data**, and `Interpreter::parts` gives a host that draws its own report the
  same parts as the one in a terminal.
- **Properties can be read and not set.** Go hosts could only offer methods.

- **A program can be changed while it runs**, with `Interpreter::reload`. Godot does that
  for scripts too, and says little about what is kept. Here the rule is one sentence: what
  was changed is run again, and everything else keeps what it has. A new class takes the
  place in memory of the old one, so nothing that leads there has to be found, and every
  object is looked at once, for functions that have other code now and instances that have
  other fields. A call that waits keeps the code it began with, because how far it has got
  means nothing in any other. Copying what a program has into a new one was the other way. It can't
  carry over a function that the host keeps, or tell a value that was tuned from one that
  the program worked out.

Of what Phase 5 should allow for (see *Rune* below), keeping functions and calling in when
something happens are there. Another thread hands its result to the host, which then calls
the program, or uses `Call::work`, whose answer is a promise. The test
of it all is Lumen, which uses nothing that isn't public.

### Lumen

Lumen could be compiled into the `ghost` binary, and should not be:

- **It would cost every Ghost user for the benefit of some.** Lumen links SDL2
  and three companion libraries. Ghost today is one small self-contained
  binary that cross-compiles to nine targets; Lumen has to be built on each
  platform it ships for, and Linux players install SDL.
- **It has a different shape.** Lumen owns the main loop, the window and the
  error screen, and appends games to copies of its own binary. A script runner
  does none of that.
- **Ghost needs a real host.** A separate engine using only the public crate is
  what shows that the embedding API is good enough for anyone else.

Nothing a game sees changes either way: it still imports `lumen:canvas` and
runs with `lumen`. What it draws with may change: see *Rune* below. Pictures
taken from the Go build are what either choice is checked against.

### Rune, for games and desktop apps

[Rune](https://github.com/anomalyco/rune) is a Rust framework that draws its
own interfaces on the GPU, and brings windows, text, sound, effects and motion
with it. It replaces GPUI, which this plan named before, as the base for native
desktop apps written in Ghost, and is the first choice to replace SDL2 under
Lumen. This was written from reading it at `080b627`. *What came of it*, below, is from
building on it.

What it has that Lumen needs:

- **Shaders.** A program can take over the drawing of each frame and is handed
  the GPU to do it with. Lumen's README names shaders as the one thing that
  cannot be worked around today.
- **Sound.** Decoders for WAV, FLAC, MP3, Ogg Vorbis and Opus, and a mixer with
  a volume and a balance for each track.
- **Frames without a window**, on a clock the program sets. `make examples`
  needs that.
- **Nothing to install.** Lumen's players on Linux install SDL2 today. It also
  runs on phones and in browsers, which SDL2 leaves to us.

What stands against it:

- **It has no gamepads**, which Lumen does.
- **It draws interfaces, not sprites.** One element for each tile is the wrong
  tool, so Lumen draws its own.
- **Its GPU code is its own, and young.** It gave up `wgpu` this month. Lumen
  would be among the first to draw a game with it.
- **It is not released.** It asks its users to pin a commit, had about 400
  commits in the last two days, and takes issues but no pull requests. A bug that
  stops Lumen would wait for someone else, or need a fork.
- **It is a lot of code**: about 50 crates for a window. Only two or three of
  them come from outside Rune, which is rare and is how we want to work too. What
  it adds to a packaged game has not been measured.

So Phase 5 tries it before Phase 7 depends on it. The slice of Lumen is built
on Rune, and it stays if that slice draws the same pixels as the Go build, keeps
a frame of 10,000 sprites within its time, runs a shader, plays a sound and reads
a gamepad.
If not, Lumen is ported on SDL2 as it is, and Rune is left to desktop apps.

**What came of it: Lumen stays on Rune**, at `fe9b5cf`.

| Condition | Result |
|---|---|
| The same pixels as the Go build | Every example after 40 frames is equal to the pixel, but for see-through colours, which differ by up to 2 of 255 because SDL rounds down, and for circles, which are rounder |
| 10,000 sprites within a frame | 2.1 ms to move them in Ghost, call `draw()` for each and make one batch, measured without a GPU's part. The slowest of 99 frames took 3.2 ms |
| A shader | `examples/14_shaders`, on Mesa's software Vulkan |
| A sound | Decoded and mixed. **Not heard yet**: the machine it was built on has no sound card |
| A gamepad | On `gilrs`. **Not tried yet**, for want of one |

- **Lumen's own part is small.** A `Painter` turns vertices into pixels. One is Rune's GPU,
  and the other is Lumen's own, in plain Rust, for tests and machines without a GPU. It
  is also the way out if Rune fails us.
- **The program is 15 MB**, 5 MB packed, where the Go one was 25 MB and needed SDL's libraries
  beside it.
- **Linux needs one library more than hoped**: `libxkbcommon-x11` on X11, which not every
  desktop has. Rune says so by name when it is missing.
- **It can't be built against musl**, because it loads Vulkan and Wayland when it starts.
  Lumen's archives for Linux are built against the C library of 2018 instead, and run on
  whatever is newer.
Rune is a dependency of Lumen or of the app program, never of `ghost-lang`. It
is pinned to a commit that we keep a copy of.

What Rune does not have, Lumen writes in Rust. [Bevy](https://bevy.org) is worth
reading for much of it and is not a dependency: its renderer needs `wgpu`, and
nearly every part of it needs its app and its entities, which would compete with
the game's own loop and objects. Any code taken over from it keeps its notice.

| Lumen's own | Notes |
|---|---|
| Sprite batches, blending, clipping, targets, cameras | Behind a small interface, so that Rune can be replaced without a game noticing |
| Shaders | A game gives the shader; Lumen gives it the texture, the time and the game's own numbers |
| Images packed into one texture | So that small images do not each end a batch |
| Tilemaps, drawn in chunks | Only a chunk that changed is sent to the GPU again |
| Particles | Moved and drawn in Rust; a game sets the rules |
| Collision | Boxes, circles, slopes and tiles, with sliding along walls |
| Gamepads | Behind an interface of its own, on `gilrs` to begin with: see *Dependencies* |

Whatever runs for every tile or particle in every frame is Rust, and whatever
decides what happens in the game is Ghost. Physics with joints and stacking is
not planned for 1.0: it is a large subject, and few 2D games need it.

**Desktop apps** come after 1.0, and *Tags* are designed with them in mind. They are a third
program next to `ghost` and Lumen, with its own way to package an app into one file. Rune has
a crate for being driven from another language, which is sent only what changed
in the tree of elements, and it runs JavaScript interfaces in much this way
already. A Ghost class with a `view()` method can say the same, as an `App` in the terminal does.

Both ask for things from the host API that Lumen today does not, and Phase 5
should allow for them:

- A host keeps Ghost functions and calls them much later, and lets go of them.
- The host owns the main loop and calls in when something happens, not each
  frame.
- Work on another thread hands its result to the interpreter's thread.
- Building a few hundred short-lived host objects for a frame is cheap.

### Hazards that Go does not have

| Hazard | Rule |
|---|---|
| A stack overflow aborts the process, and stacks can be small | Limit parser and compiler nesting, and callbacks from library functions; test each limit on a 1 MB stack in debug and release |
| `1 + 1 + 1 + …` is one level deep to the parser and one level per operator in the tree | Walk the left side of a chain in a loop, not by recursion |
| A compiler bug reads the wrong register instead of failing | Verify every chunk in debug builds, and run fuzzing against those builds |
| Jumps and constants outgrow their operands | Wide forms, tested with a generated file of 100,000 statements |
| Dropping a deeply nested list recurses | Drop collections iteratively |
| A callback that changes the list being walked panics on a `RefCell` borrow | Never hold a borrow across a call into Ghost; test each callback method with a mutating callback |
| Integer overflow panics in debug and wraps in release | Checked arithmetic only, enforced by lint in `ops` |
| Slicing a string inside a character panics | Index by character through one helper |
| `HashMap` order is random | Use an insertion-ordered map for anything a script can see |
| Failed allocations abort | The size checks in C5 |
| `regex` treats `\d` and `\w` as Unicode; Go's are ASCII | Translate classes so `"é".matches("^\\w$")` stays false |

### Dependencies

As few as possible, and Rust of our own by preference. A crate is taken on only
if all of these hold:

- It does something we would likely get wrong or could not test.
- Our own code uses it through one file, so that it can be replaced.
- This table says why.

| Crate | Used by | With it come | Why not our own |
|---|---|---|---|
| `regex` | `ghost-lang` | 4 more | Never slow on any pattern, as in Go. An engine that is both that and fast is years of work. |
| `jiff` | `ghost-lang`, optional | 2 more | Time zones and their history. The rules change several times a year. |
| `rustls` with `ring`, and `webpki-roots` | `ghost-lang`, optional (`https`) | 17 more | `https` for `fetch()`: encryption, and whom to believe. Nobody should write that alone. It makes the program 1.6 MB bigger. `rustls` recommends `aws-lc-rs` instead of `ring`, which is ready for quantum computers and costs 2 MB more: a change of one line, once that matters. |
| Cranelift | `ghost-lang`, optional | about 30 more | Machine code for two kinds of processor (`machine/code/make.rs`, its `steps.rs` and `worker.rs`). *Plain* code would have been simple enough to write ourselves. Learned code is only fast if somebody decides well what is kept in the processor's few registers, and that is years of work. It makes the program 5 MB bigger, and a host that minds can leave out the feature `machine-code`. |
| Rune | Lumen | 2 or 3 from outside Rune | Windows, text, sound and the GPU on every platform. |
| `gilrs` | Lumen | 9 to 20 | Every gamepad numbers its buttons differently, on three systems, and testing that takes the gamepads. To be replaced once Lumen runs and there are some to test with. |

The line editor of the REPL was to be `rustyline`, which brings nine to twelve
more. `ghost-cli` has its own instead (`editor.rs`): moving in the line, history,
searching it with Ctrl-R, and pasting several lines at once, over four calls to
the terminal. The Windows console already edits lines, so it is left to that.

The front end, the machine, the collector, random numbers, JSON, and HTTP on both
sides are written on `std` alone.

## 7. Conformance suite

Built, in `conformance/`: 2,421 cases that run in seconds. CI runs all of them
against each change. `conformance/README.md` describes the format.

The Go tests assert on Go objects, so they do not carry over. Their *programs*
do: they were logged from the scanner while the Go tests ran, not copied by
hand. The rest are the bundled examples, the documentation snippets that run on
their own, every library function and method called wrongly, and at least one
case for each entry in §4.

- **It was held to Go first.** Up to `c9b6eda` every case also ran against Go, and
  had to print what Go prints, including the recorded misbehaviour where the ledger
  says Go is wrong. That is where the answers come from. Then `let` and `;` made
  programs Go cannot read (D21). `ghost convert` rewrote the cases, but for 74
  that are broken on purpose, are typed at the prompt or run text, which were changed
  by hand. A script then compared each answer with the one Go had agreed to, leaving
  out positions and quoted lines. 15 differ, and each was read: 2 are the help text,
  2 a corrected document and a change of notation, and 11 are reports that name `let`,
  or say once what used to be said twice.
- **The front end is held to all of it already.** `cargo test` puts every case
  through the Rust scanner and parser, whether or not the machine can run it yet: a syntax error has to be reported exactly as the
  case says, and every other program has to be read without one. It then damages
  each program at random and checks that the parser finishes without a panic, on
  a 1 MB stack, and that what it accepts compiles to bytecode that passes
  verification.
- **Unstable values** (time, versions, directory names, ports) are masked by the
  runner.
- **Not covered yet:** colour, the line editor, documentation
  snippets that need context to run, and random sequences, which wait for D5.

The front end has been compared this way: more than 400,000 damaged programs through both
parsers. Go accepted some that Rust refuses, and the reverse, and each kind is
now a ledger entry (L14–L24, L28–L34).

So has the machine: 3,000 generated programs with functions, closures, loops,
destructuring, defaults, `switch` and templates, run by both. The only differences
left were entries in the ledger, such as L4 and L10.

`examples/` needs care as a baseline. Of the 27 top-level programs that run
without a server or plugin, 23 exit cleanly with the same output twice.
`ada.gs` and `module.gs` are broken (they build classes without `new`),
`abort.gs` fails on purpose, and `mud.gs` animates.

## 8. Phases

Each phase ends on a check that either passes or does not.

| Phase | Work | Done when |
|---|---|---|
| **0. Groundwork** *(done, but for the † entries and the crate name)* | Freeze Go. Build §7 and record Go's answers. Fix the † entries in §5. Run the memory spike (D8) on a cut-down register machine: calls, closures, lists, instances and one native object. Report pauses and the programs in `benchmarks/`. Reserve the crate name. | The suite passes against Go, and every §4 entry marked *run* has a case. |
| **1. Front end** *(done)* | Scanner, parser, faults, renderer, colour, source registry. | Every syntax-error case matches byte for byte. The parser survives fuzzing without a panic. |
| **2a. Compiler and machine** *(done)* | Bytecode, `ops`, numbers and strings, variables, control flow, functions and closures, the call path, spans and trace frames. | The matching `lang/` cases pass, including every fault's position. Chunk verification holds under fuzzing. `fib` and the tile grid meet their target. |
| **2b. Language core** *(done)* | Classes and traits, modules, value methods, list arithmetic, dates as values, collection, the crash limits in §4.2. Shared layouts and cached lookups for instances and maps. A limit on library functions calling back into Ghost. | `lang/` and `errors/` pass. Every program in §4.2 returns a fault. Entities, allocation and the pause limit meet their targets. |
| **3. Standard library** *(done)* | `math`, `random`, `json`, `path`, `file`, `os`, `date`, `ghost`, then `http`. They are independent, so this phase parallelises. | `stdlib/` passes, and every row in §9 has a case. |
| **4. Command line** *(done on Linux; not yet run on macOS and Windows)* | Flags, exit codes, REPL with its own line editor, history (moved from the temp directory to the user's data directory), `-t`, `-i`. | `cli/` passes on Linux, macOS and Windows. |
| **4b. Variables and statements** *(done)* | `let`, `const`, `;`, `export` as in TypeScript, and `ghost convert`. macOS and Windows join the checks at the same time. | Every case, example and benchmark is converted and answers as before. No benchmark is slower. |
| **4b½. Error reports** *(done)* | *What the terminal shows* in §6, but for what needs `ghost test` and `ghost check`. | What fails in the suite, and where, is as before, and each change of wording was compared. Every failure in the suite can be drawn at any width. |
| **4c. Classes** *(done)* | D13 and *Classes* in §6. | Every rule there has a case, and the page of the documentation is rewritten. |
| **4d. The rest of the language** *(done)* | *The rest of the language* in §6 *(done)*. Then `fmt` *(done)*, `check` *(done)* and `test` *(done)*. | The same. |
| **4d½. Types** *(done)* | *Types* in §6, with `ghost:reflect`. | The same. Code without types is no slower, and code with types everywhere at most 5%. A container written in Ghost makes a class with what its constructor asks for. |
| **4e. Waiting** *(done)* | `async`, `await`, promises, `yield`, and the turns a host gives. | The same, and a server answers one request while another waits. |
| **4f. The library** *(done)* | Steps 1 to 3 of *A library for any program*. It can go on beside the phases after it. | Each module has its audit, its cases and its page. |
| **4g. Tags** *(done)* | *Tags* in §6. Its steps 1 to 3 come after step 1 of the library and before step 2, since `http` gives back pages that are made of them. Step 4 is part of that. | As each of its steps says. |
| **5. Embedding** *(done, but for trying a sound card and a gamepad)* | The host API and its documentation. Port a slice of Lumen on Rune: window, canvas, image, a batch of sprites, a shader, one sound and a gamepad. | A Lumen example runs on Rust Ghost, and the API needed no type it did not already expose. *Rune* in §6 is decided. |
| **6. Machine code** *(done, D26)* | Machine code for functions and loops that run often, as an optional part (see *Machine code* in §6). | The suite passes with it on and off. `calls`, `grid` and `entities` run at least twice as fast as on bytecode, and compiling does not cost a frame more than 1 ms. |
| **7. Lumen** *(everything that the Go build has; not tilemaps, particles and collision, which are new)* | The rest of the engine, in its own repository: audio, fonts, tilemaps, particles, collision, filesystem, `build` and `package`, the error screen. | Every bundled example runs headless as `make examples` does today, and looks the same as the Go build. A packaged game runs on all three platforms. |
| **8. Hardening** *(done)* | Differential fuzzing, long-running leak tests, performance. Run Chisel's and Studio's suites. | No unexplained difference. Memory is flat over a long loop that creates closures and instances. Every benchmark meets its target, inside Lumen as well as alone. |
| **9. Cutover** | See below. | `1.0.0` is tagged from Rust. |

Lumen comes before cutover on purpose: `1.0.0` freezes the host API, and the
largest host should have finished using it first.

Phase 5 is late only because it depends on the others. **Sketch the host API
against Lumen's code during Phase 2**, since it constrains how values are
represented.

### Cutover

1. *(done)* Take Go out of the repository. Existing `go get` versions
   keep resolving, because they come from tags.
2. *(done)* Rewrite `CLAUDE.md`, `Makefile`,
   `README.md` and `SPEC.md`, which leaves its lists of things to do behind.
3. *(done)* Replace the workflows with `cargo fmt --check`, `clippy -D warnings`, tests
   on three platforms, and the conformance suite.
4. *(built)* Release with the **same archive names and `checksums.txt`**, so that
   `install.sh` works unchanged. Its archives for Linux have to run on any
   distribution, as Go's do, so build them against musl. Release Lumen's port
   alongside it, with an `install.sh` of the same kind and nothing else: no Homebrew
   cask and no crate. Keep the check that the tag matches the version.
5. Publish `ghost-lang`, which until then programs take from this repository. It reads the pages of `docs/`, which
   a crate has to bring along. Swap `go install` for `cargo install` on the site.
6. *(done)* Say what changes for older programs, from the *Breaks* column of §4: `docs/upgrading.md`.

### Risks

| Risk | Response |
|---|---|
| Rune changes under Lumen, or stops | Pinned to a commit we keep a copy of, and Lumen's drawing goes through its own interface. SDL2 is the way back until Phase 5 passes |
| Lumen is stranded between implementations | Both are in its repository until Phase 7 passes, and the Go one is not changed |
| Fixes break existing scripts unnoticed | The *Breaks* column, and running Chisel's and Studio's suites in Phase 8 |
| Two implementations drift while the port runs | Go is frozen from Phase 0 |
| The value representation proves wrong late | The Phase 0 spike and the Phase 2 API sketch |
| Optimisations change behaviour | Each has a switch that turns it off, and the suite runs both ways |
| Machine code goes wrong where bytecode is right | It is optional, leaves everything unusual to the interpreter, and has a switch to turn it off. The suite runs with it, without it, and with code made of everything at once |
| Chasing speed delays the port | Layouts, caches and registers are designed in from the start; anything else waits for a profile |

## 9. Parity checklist

`SPEC.md` §8–§10 is the full reference, and this the tally. All of it is there: what has
changed since is in *Breaks* and in the decisions, and the names of every function and
method that Go registers were compared with the pages in `docs/reference`.

**Language**
- [x] The 27 reserved words, comments, optional semicolons, line continuation
- [x] Strings with escapes, template literals with nesting, integers and decimals
- [x] Every operator, elementwise list arithmetic with broadcasting, ranges, ternary
- [x] Block scopes, walking assignment, list and map destructuring
- [x] `if`, `while`, both `for` forms, `switch` with value lists, `break`, `continue`
- [x] Functions, closures, defaults, rest, spread
- [x] Classes, `extends`, `super`, traits, per-instance fields, member collision errors
- [x] All import forms, `scheme:name`, circular-import report
- [x] A 4,096-call limit

**Errors**
- [x] Ten kinds, positions with widths, eight-frame trace with a count of the rest
- [x] Nearest-name suggestions, missing-import help, long-line windowing, tab handling
- [x] The colour rules: `NO_COLOR`, `TERM=dumb`, `FORCE_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, real terminals, Windows

**Values** — methods on
- [x] string, number, list, map, boolean, null, date, duration

**Modules**
- [x] `console` (8) and `type`, the only globals
- [x] `math`: scalar, predicates, statistics, arrays, linear algebra, constants, noise
- [x] `date`: construction, zones, calendar arithmetic, differences, durations, boundaries, formatting
- [x] `random`, with one generator
- [x] `file` (11), relative to the script
- [x] `path`, `os`, `json`, `http`
- [x] `ghost`: `abort`, `execute`, `identifiers`, `version` (`extend` per D6)

**Tooling and embedding**
- [x] `ghost`, `ghost file`, `-h`, `-v`, `-t`, `-i`; exit status 1 on failure
- [x] REPL with history and persistent state
- [x] Run, call, output and report writers, quiet mode, faults as data
- [x] Host functions, modules, properties and classes, under `ghost:` or a host's scheme
- [x] Setting the random seed from the host
