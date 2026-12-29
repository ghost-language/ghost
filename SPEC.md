# The Ghost Specification

*What Ghost 1.0 is: the language and the standard library that a program can be
written against and keep relying on through the rest of the 1.x line.*

Sections 8 to 10 say what every part of the language, the library and the command
does. Where this document and `ghost` disagree, one of them has a bug: check what the
implementation does, then correct whichever is wrong. The cases in `conformance/` hold
the implementation to it, and `docs/` has the same for people who want to learn it.

How Ghost moved from Go to Rust, and why the language is the way it is, is in
[`RUST.md`](RUST.md). A number such as D17 is one of the decisions there.

---

## 1. Vision

Ghost is a small, embeddable scripting language. It is made to be the layer *inside* a
larger program, such as a game, a tool or an engine, the way Lua is, but with a syntax and a
standard library that feel familiar to anyone who knows JavaScript, TypeScript or PHP.
It is as much at home on its own: a script, a web server and an app in the terminal need
nothing but the `ghost` command.

There are four commitments, in this order:

1. **Code that is a joy to read and write.** Chains of methods read as sentences.
   Classes look like TypeScript. Nobody should have to remember quirks of Ghost on top
   of what they are trying to do.
2. **Fast enough to forget about.** Ghost scripts run inside of frames of a game, so
   calls, fields and arithmetic are what it is built around, and nothing it does by
   itself, such as freeing memory, may take a noticeable part of a frame.
3. **A standard library that anticipates what its users reach for**, covers it
   completely, and never surprises them with a corner that is half finished.
4. **Errors that teach.** Every failure says what is wrong in a sentence, shows where,
   says what the values were and where they came from, and what would fix it if that
   is known. A program can't crash the one it is embedded in.

## 2. Inspirations

Ghost borrows on purpose, and it is more useful to name the sources than to speak of
"familiar syntax":

- **JavaScript and TypeScript**: classes, `let` and `const`, `export`, `async` and
  `await`, arrow functions, template literals, `private` and optional types with a `:`.
- **PHP and Laravel**: types that hold while the program runs, traits, and the idea that a
  library covers its subject completely, with a written convention for names. `ghost fmt` sorts
  imports the way *Perfectionist* does, and `Route` in `ghost:http` reads like Laravel's.
- **React**: tags, components as functions, and `children`.
- **date-fns and Temporal**: the `date` module is a set of functions over an instant that
  never changes, with patterns such as `yyyy-MM-dd` (§9.5), and durations keep their parts.
- **NumPy**: the rules by which `+ - * / %` work on lists (§8.4).
- **Lip Gloss, Bubble Tea and Bubbles**: what `ghost:terminal` draws, and the parts of apps.
- **Rust and Elm**: how a failure is reported.

## 3. What 1.0 promises

- **Programs keep working.** The syntax, and the names and the behaviour of the standard
  library, stay through the `1.x` line. New versions add. What was a mistake in Ghost
  itself, where it does something other than this document says, may be put right.
- **No program can crash its host.** Every failure comes back as a value that the host
  can read, a runaway recursion and a mistake in Ghost itself included.
- **Reports are for people.** Their wording is not a promise and gets better. A program that
  has to tell failures apart uses their `kind` (§8.11), and a tool uses the data behind a
  report, not its text.
- **The API for programs in Rust** follows the versions of the crate `ghost-lang`.

## 4. What Ghost leaves out

- **A package manager, for now.** `import` reads a file next to the importing one or a
  module of a scheme such as `ghost:` (§8.9). Nothing is fetched. Names like
  `@vendor/package` are kept for packages, so that they can come in a `1.x`.
- **Threads in the language itself.** Everything of a program runs on one thread, and other
  code only gets its turn at an `await` (§8.12), so nothing needs a lock.
- **Macros and decorators.** A program is what it says, to whoever reads it.
- **Types that have to be there.** They are optional and checked while the program runs (§8.7).

## 5. Platforms

| | |
|---|---|
| Written in | Rust, with few dependencies: `regex`, `jiff` for time zones, `rustls` for `https`, and Cranelift for machine code |
| Runs on | macOS, Linux and Windows, on x86 and ARM |
| Comes as | One program without anything beside it, from the releases on GitHub or `install.sh`; and as the crate `ghost-lang` |
| Checked by | The programs in `conformance/`, also with a collector that never rests, on Linux, macOS and Windows |

## 6. Architecture

```
text ──▶ scanner ──▶ parser ──▶ tree ──▶ compiler ──▶ bytecode ──▶ machine
            │          │                    │                         │
            └──────────┴────── faults ──────┴─────────────────────────┘
                                 │
                   explain (reads the source again) ──▶ render
```

| Part of `crates/ghost-lang/src` | What it does |
|---|---|
| `scanner.rs`, `token.rs` | Turns text into tokens, and goes on after a mistake |
| `parser/`, `tree.rs` | Turns tokens into a tree, and reports every mistake in a file at once |
| `compiler/`, `bytecode.rs` | Turns the tree into instructions for a machine with registers. Constants are worked out here |
| `machine.rs`, `machine/` | Runs them. Each place that uses a member remembers where it found it last (`Site`) |
| `value.rs`, `heap.rs` | What a value is, and the memory that objects live in. Collecting it is done in small steps between instructions |
| `ops.rs` | Everything that is true of an operator, whoever applies it |
| `library/` | The modules, and the methods of values |
| `fault.rs`, `explain.rs`, `render/` | What went wrong; what the values were called, where they came from and what would help; and how that is drawn |
| `machine/check.rs`, `format/`, `convert.rs` | `ghost check`, `ghost fmt` and `ghost convert` |
| `host.rs`, `interpreter.rs` | What programs in Rust use (§10.3) |

`crates/ghost-cli` is the `ghost` command and its prompt, `conformance/` the programs that
Ghost is held to, and `benchmarks/` the ones it is timed with.

## 7. Naming Conventions

This is the convention every name in Ghost's language and standard library follows, so that
a new one has a rule to follow and not only precedents to imitate. It is that of JavaScript
and TypeScript, because the syntax of classes is theirs as well.

### The rules

**Names are `camelCase`.** Functions, methods, module names, and properties —
`toLowerCase`, `indexOf`, `isPrime`. Classes are `StudlyCase`, matching the
JS/TS convention the class syntax already follows.

**Actions are verbs.** `push`, `pop`, `split`, `trim`, `reshape` — not
`pusher`, `splitting`, `trimmed`. A method name is the imperative form of what
it does.

**Predicates ask a yes/no question and read like one.** Every boolean-
returning library function is named `isX` or `hasX` — `isNaN`, `isEven`,
`isPrime`, `isFinite`, `hasA`. If a name doesn't read as a question, it
shouldn't return a boolean.

**Conversions read left to right, target last.** `toString`, `toNumber`,
`toLowerCase`, `toUpperCase` — the type or form being converted *to* is always
the suffix, so the name reads the same direction as the conversion happens.
`toString()` in particular is universal: every value type answers it,
booleans and null included, so a reader never has to check whether a
particular type happens to support turning itself into a string.

**Modules are lowercase domains, not types.** `math`, `date`, `random`,
`console`, `os` name a *place* an operation belongs, not a kind of value.
Before adding a method to a module, ask which domain the operation is really
in — randomness belongs in `random`, not `math`; a calendar instant belongs in
`date`, not `os`; pausing or ending the program itself belongs in `os`, not
`date`, which is why `os.sleep()` lives beside `os.exit()` rather than beside
`date.now()` — rather than adding a method to whichever module is already
open.

**A name means one thing.** If two modules define a method with the same
name, they'd better mean the exact same operation with the exact same
arguments — the way `a + b` and `math.add(a, b)` are one operation reached two
ways. If the arguments or the answer differ, the
names have to differ too, however closely related the operations are.
`random.integer()` and `random.random()` draw from the same generator, but one answers a
whole number and the other a fraction, so they don't share a name.

**A getter and its setter don't share a name.** A property that can also be
set through a method call needs two different words — one to read it, one to
change it (`random.currentSeed` the property, `random.seed()` the method) —
so that which one a piece of code means is never a guess from context alone.
Classes written in Ghost do not follow this: they have `get` and `set`, and one
name for both (§8.8).

**A read-only accessor is a property when it costs nothing to answer, and a
method when it doesn't.** A property answers a stored or trivially-derived
value with no meaningful computation behind it — `os.name`, `ghost.version`,
`random.currentSeed`. A method is used when the read does real work or walks
something — `os.args()` builds a fresh list from the process's argv,
`ghost.identifiers()` walks the current scope; both correctly take `()`
because a reader should be able to tell "this is free" from "this does
something" without opening the implementation.

**Errors describe, they don't locate.** This is a naming discipline as much
as an error-message one: `` "`%s` is not defined" ``, not a sentence built
around a position. See §8.11 for the full rules — they're the same spirit
applied to sentences instead of identifiers.

**One name for an operation.** There is no second spelling: `contains` and not also `includes`,
`slice` and not also `substring`. Somebody who types the name another language has is told
the right one.

### Breaking changes

Within `1.x` a name is never taken away or given another meaning (§3). One that turns out badly
can get a better one beside it, and the old one is then no longer in the documentation.

---

## 8. Core Language Reference

`ghost convert` rewrites programs from before 1.0, which had no `let` and no `;`.

### 8.1 Lexical Structure

- **Comments:** `#` and `//` for line comments; `/* ... */` for block comments
  (block comments do not nest).
- **Identifiers:** start with a letter (any Unicode letter) or `_`; continue
  with anything that is not whitespace, a bracket/brace/paren, an operator
  character, or `. , ' " ; :`.
- **Numbers:** integer and floating-point literals, with an optional
  fractional part and an optional scientific-notation suffix (`1e10`,
  `1.5e-3`). Whole numbers can also be written in binary, `0b1101`, and in hexadecimal,
  `0xff`, and a `_` can stand between any two digits, `1_000_000`. There is no octal, and `toNumber()` reads none of these.
- **Strings:** single- or double-quoted, with backslash escapes for `\n \t \r
  \\ \" \'`, and `\u{1f47b}` for a character by its number in hexadecimal (any
  other `\u` is reported); any other escaped character is passed through literally
  (backslash included), so that `"\d+"` is a pattern as it stands. Strings may span multiple lines literally.
- **Template literals:** backtick-delimited, JS-style, with `${expr}`
  interpolation (see §8.10). Interpolations nest (`` `${ `${x}` }` ``); the
  scanner tracks brace depth per open interpolation so a `}` belonging to a
  nested map literal or block does not close the interpolation early.
- **Keywords** (33, case-sensitive, all lowercase): `and as assert break case catch class
  const continue default else export extends false for function if import in
  let new null or return super switch this throw trait true try use while`. Each is an
  ordinary name after a `.` and as the key of a map. `from` is a word only in an
  `import`, before the path, and a name everywhere else.
- **Statement separation:** a statement ends with `;`. One that
  ends with its own block needs none: `if`, `while`, `for`, `switch`, `try`, and a
  function, class, trait, interface or enum that is declared rather than assigned. The last
  statement before a `}` or the end of the text may leave it out. A `(` or `[`
  that starts a line never continues the line before; other operators and `.` do,
  so a chain of methods can be written one to a line. A missing `;` is reported
  right after the statement it belongs to.

### 8.2 Values and Types

`type(value)` and every error message use these exact names:

| Type name | How one is made |
|---|---|
| `null` | `null` |
| `boolean` | `true`, `false` |
| `number` | `42`, `1.5`, `0xff`, `1e-3` |
| `string` | `"..."`, `'...'`, a template `` `...` `` |
| `list` | `[1, 2, 3]` |
| `map` | `{ key: value }` |
| `set` | `new Set([1, 2, 3])` |
| `bytes` | `new Bytes([137, 80])`, `text.toBytes()`, `file.readBytes()` |
| `matrix` | `new Matrix([[1, 2], [3, 4]])`, which is imported from `ghost:math` |
| `pattern` | `new Pattern("[a-z]+")` |
| `function` | `function`, `=>`, a method, and every function of the library |
| `class`, `trait`, `interface`, `enum` | By their declaration (§8.8) |
| `type` | By its declaration (§8.7) |
| `instance` | `new Name(...)`, a case of an enum, a promise, a generator, an error |
| `date` | The module `date` only |
| `duration` | `date.duration()`, `date.durationBetween()` |
| `html` | A tag of HTML (§8.13), `new Html(text)` |
| `library_module` | What `import "ghost:math"` binds, and `console` |

**Numbers are one type with two forms**, whole numbers of 64 bits and fractions as
IEEE 754 has them. `type()` calls both `number`, and they are equal if they are worth the same.

- `+`, `-`, `*` and `%` of whole numbers give a whole number, which is exact. One that would be too
  large is a `Value` error: nothing wraps around.
- `/` always divides exactly, as in Python: `1 / 2` is `0.5`. `4 / 2` is a fraction inside, shown
  as `2`, and can be the place of an item in a list as any fraction can that is worth a whole number.
- With a fraction on one side the result is a fraction.
- Dividing by zero is a `Value` error.

### 8.3 Variables and Scoping

`let` makes a variable and `const` one that cannot be assigned to again. What a
`const` holds can still change inside: a list in one can grow. `let name;` is
`null` until it is assigned. Either can have a type (§8.7). `=` only ever changes a variable that exists:

```ghost
const limit = 3;
let count = 0;

function add() { count = count + 1; } // changes the one outside
```

These are faults found before anything runs: assigning to a name that nothing
declares, declaring a name twice in one block, assigning to a `const`, and using a
name in its own block before the line that declares it. A nearby name is suggested
where there is one. A function may use what is declared below it, as long as that
has run by the time of the call.

Scoping is lexical: closures capture their defining environment, and blocks
(the body of an `if` or `else`, a `while`, a `for`, a `for ... in`, a matched
`switch` case, or a function) each have names of their own. What is declared inside a block does not outlive it, and may
have the name of something outside, which it then hides in the whole block. To
keep a value computed in a branch, declare the name before the branch:

```ghost
let result;
if (ready) { result = compute(); } else { result = fallback(); }
```

A `for`/`for ... in` loop declares its control variable(s) with `let` or `const`
and binds them **once per iteration**, in that iteration's own scope. Two things follow. The control
variable neither leaks a stray binding into surrounding code nor disturbs an
existing variable of the same name outside the loop. And a closure created in
the loop body captures the value its own iteration ran with, rather than
sharing one binding with every other iteration.

**Taking a value apart.** A pattern gives several names a value at once:

- `[a, b]` takes the elements of a list by position. One that the list does not
  have is `null`, as `list[i]` is.
- `{a, b: c}` takes the value of the key `a`, and that of `b` as `c`. It takes apart
  a map, where a missing key is `null`, or anything else that has properties: an
  instance, a class, an enum or a module, where a missing one is the fault it always
  is, and a private one is private.
- `{a = 1}`, `{b: c = 1}` and `[a = 1]` say what a name is instead of `null`. It is
  worked out only if it is needed, and can use the names before it.
- `...rest` at the end takes what is left over: in `[ ]` as a new list, in `{ }` as a new map, which needs
  a map to take it from. It is empty and never `null` if nothing is left, and has no default.

A pattern can stand:

- after `let` or `const`: `let {x, y} = point;`
- for a parameter of any function, with a default of its own if there may be no
  argument: `function draw({x, y = 0} = {}) {…}`. Its names are variables of the
  function, declared from left to right with the other parameters. It cannot be a
  rest parameter, nor declare a field;
- for the value in `for (let {name, score} in players) {…}`, also after a key;
- on the left of `=`, without defaults, to change variables that exist:
  `[a, b] = [b, a];`

A pattern has only names in it, no other patterns and no `obj.x`. Taking
apart a value of another sort is a type error. There is no chained assignment
(`a = b = 5` does not parse as one assignment to both).

### 8.4 Operators

| Category | Operators | Notes |
|---|---|---|
| Arithmetic | `+ - * / %` | On numbers: standard, with the rules above. On lists: elementwise with **NumPy-style broadcasting** — see below. A `matrix` follows the same rule, beside another, a list or a number (§9.2). On strings: only `+` (concatenation); `-`/`*`/`/`/`%` on strings are a type error. On an instance of a class that is written in Rust: what that class says, see below. |
| Type | `is` | `value is Type`, for classes, traits and interfaces. See §8.8. |
| Comparison | `< <= > >=` | Numbers and strings only (strings compare lexicographically). **Not supported between two lists** — deliberately: neither an elementwise nor a lexicographic reading was judged obviously correct. Dates support `< <= > >=` as instant ordering, independent of which time zone either `Date` is attached to (§9.5). |
| Equality | `== !=` | See §8.5 — this is one of the language's most distinctive behaviors. |
| Logical | `and`, `or`, `!` | Words, not `&& \|\|`. `!` is the only prefix logical operator. They take any value (§8.5 says what counts as false) and always answer `true` or `false`, never one of their sides: `??` is for defaults. **`and` and `or` short-circuit**: the right side is worked out only when the left one leaves the answer open. So `user and user.isReady()` is safe when `user` is `null`. A value written out beside one, as in `name or "nobody"` and `x == 1 or 2`, can only be a mistake and is a syntax error that says what to write. |
| Unary | `-`, `!` | `-` negates a number, and an instance of a class written in Rust that says how. `!` follows Ghost's truthiness rules (§8.5), not "must be boolean." |
| Range | `a..b` | Inclusive integer range, producing a `list`: `1..5` → `[1, 2, 3, 4, 5]`. Descending (`a > b`) produces an empty list rather than counting down. |
| Range without its end | `a..<b` | `0..<3` → `[0, 1, 2]`, and empty when `b` is not above `a`, so that `0..<list.length()` is every place in a list. |
| Ternary | `cond ? a : b` | Standard. |
| Optional chain | `a?.b`, `a?.b()`, `a?.[b]`, `a?.()` | `null` if `a` is `null`, and then nothing after it in the chain is worked out: `a?.b.c(d())` never calls `d`. Brackets end a chain. Only what is before the `?.` may be `null`: a property that does not exist is a fault as ever, and a chain can't be assigned to. |
| Fallback | `a ?? b` | `b` if `a` is `null`, and then only. It binds tighter than comparisons and looser than sums: `a ?? 0 > 5` is `(a ?? 0) > 5`, where JavaScript reads `a ?? (0 > 5)`. There is no `??=`. |
| Assignment | `=` | Changes what exists, and never declares (§8.3). What it changes is a name, an item (`list[0] =`, `map["k"] =`) or a property (`instance.field =`, `map.key =`). |
| Compound assignment | `+= -= *= /= %=` | `target = target + value`, with the target worked out once. |
| Increment/decrement | `++ --` | Postfix only (`x++`, not `++x`); operates on a variable, an index, or a property holding a number, mutating the target and evaluating to its value *before* the change — `list[i++]` reads index `i` and then advances it, `while (j++ < n)` tests the old `j`, matching C/JS postfix semantics. |
| Indexing | `a[b]` | Lists (integer index), maps (a string, number, boolean, date, class, trait, interface, enum or instance, which is a key as itself, whatever its fields are), strings (integer index, returns a one-character string), bytes (integer index, answers a number from 0 to 255). Out-of-range list/string indices and missing map keys all answer `null` rather than erroring — contrast with `list.slice()`, which fails. |
| Member access | `a.b`, `a.b()` | Property read/assignment vs. method call, disambiguated by whether `(` follows. |

**Broadcasting** is NumPy's rule, used by both the `+ - * / %` operators on lists *and* the
`math` module's arithmetic-as-methods (`math.add`, `math.multiply`, ...) —
one operation, reached two ways:

```
[1, 2, 3] * 2; // [2, 4, 6]: a scalar repeats
[1, 2, 3] + [10, 20, 30]; // [11, 22, 33]: paired elementwise
[[1, 2], [3, 4]] + [10, 20]; // [[11, 22], [13, 24]]: a row repeats down a matrix
```

Joining two lists end-to-end is a **method**, not `+` — `first.concat(second)`
— because the operators are reserved for arithmetic.

**Classes written in Rust** can say what the five operators of arithmetic do with an
instance on either side, and what `-` before one makes (`docs/embedding.md`), for what is like a
number: a vector, a length. The class of the left side is asked first, then that of the right one if it is
another. If neither has an answer, the report is the one that anything else gets: `can't divide a
vector by a color`. A class that says nothing takes no operator. Comparing is not a part of
this, a list of instances is still refused, and classes written in Ghost have no operators of their own.

### 8.5 Equality and Truthiness

**What counts as false:** `false` and `null`, and nothing else. `0`, `""`, `[]` and
`{}` count as true, unlike in JavaScript, Python and PHP, which each have a list of
their own. The rule is the same for `if`, `while`, `for`, `? :`, `!`, `and`, `or`
and what a function given to `filter`, `find`, `some` or `every` answers. A program
that means "not empty" says so: `name != ""`, `list.length() > 0`.

Before 1.0 an empty string counted as false as well.
`ghost convert` can't tell where a program relied on that.

**Equality (`==`/`!=`) is comparison, not coercion**, and behaves differently
depending on the pair of types involved:

| Left / Right | Result |
|---|---|
| Same primitive type (number, string, boolean) | Value equality, as expected. |
| Either side `null` | `true` only if *both* sides are `null`; otherwise `false`. This is the one cross-type comparison that is allowed and does not error. |
| Both `list` | **Deep structural equality**, to any depth. |
| Both `map` | **Deep structural equality**, to any depth, same keys each with an equal value. |
| Both `set` | The same things are in both, in whatever order. |
| Both `bytes` or both `pattern` | The same bytes, or written the same. |
| Both `matrix` | The same size and the same numbers, whatever their form. |
| Both `instance` | **Identity** — two separate instances with identical fields are not `==`. |
| Both `date` | Instant equality, independent of either operand's attached time zone (§9.5). |
| Both `duration` | **Structural equality** — all six components equal (§9.2). Ordering (`< <= > >=`) stays unsupported, the same reasoning as `list`. |
| Both `html` | The same text. |
| Both of any other type | **Identity**. |
| Two types, neither `null` (`5 == "5"`, `[1] == {}`) | **Type error**, not `false`: such a comparison is nearly always a mistake, and `false` would hide it. Items of a list and values of a map that differ in type are just not equal. |

`contains()`, `unique()`, `indexOf()` and `switch` compare as items of a list are: what differs in type is not
equal.

### 8.6 Control Flow

- **`if (cond) { } else if (cond) { } else { }`** — the parentheses around the
  condition are mandatory.
- **`while (cond) { }`**.
- **One statement needs no braces** after an `if`, an `else`, a `while` or a `for` *(since 1.1)*: `if (done) break;`.
  It has to begin on the line on which the `)` or the `else` is. On the next one it is a syntax error, as a second
  line would look as if it belonged to it too. It ends with its `;`, also before an `else`. An `else` belongs to the
  nearest `if`. What makes a name (`let`, `const`, a function, a class) needs the braces, and so
  does an `if` whose value is used. The blocks of `switch`, `try` and functions always have them.
- **`for (let i = 0; i < n; i++) { }`** has three clauses. The last takes any assignment, also
  `i += 2` and `i++`.
- **`for (let value in iterable) { }`** and **`for (let key, value in iterable) { }`**
  go through a `list`, `set`, `bytes` or `string` (letter by letter), with the place for a key, a `map` in the order in which its keys
  were added, and a generator (§8.12). A `map`, a `set` and `bytes` are walked as they were
  when the loop began. Anything else is a type error, whose help says what can be.
- **`switch (value) { case a { } case b, c { } default { } }`** runs the block of the first case
  that fits. Nothing falls through and no `break` is needed; a case can list several values. At
  most one `default` is allowed. A value of another type
  just does not fit.
  A test can also be **`is Type`**, which is true when `value is Type` would be, and
  can stand beside values: `case is Circle, is Square, null { }`. `is`
  is that word only if a name follows it.
- **`break`** and **`continue`** — valid inside `while`, `for`, and
  `for ... in`; they mean the innermost loop.
- **`try { } catch (error) { }`** and **`throw error`** — see §8.11.
- **`assert condition;`** — fails unless the condition holds, see §8.11.
- **`return [expr]`** — valid inside a function or method body; an empty
  `return` yields `null`.

### 8.7 Functions

```ghost
function greet(name, greeting = "Hello") {
    return `${greeting}, ${name}!`;
}

let add = function(a, b) { return a + b; }; // anonymous, assignable

function sum(...numbers) { // rest parameter
    let total = 0;
    for (let n in numbers) { total = total + n; }
    return total;
}

sum(...[1, 2, 3]);          // spread at a call site
[0, ...[1, 2], 3];          // spread in a list literal
{ ...defaults, volume: 3 }; // spread in a map literal
{ [kind]: 3 };              // the value of `kind` is the key

let double = n => n * 2; // a short function
let area = (w, h = w) => w * h;
button.onClick = () => this.open = true;
```

- Functions are first-class values, close over their defining scope, and may
  have a name or not. One that is declared exists from its declaration on.
- A **short function**, `(parameters) => …`, returns the expression after the `=>`. One parameter without a default needs no brackets. After the `=>`
  there can also be an assignment, whose function returns `null`, or a block, which is
  that of any function and uses `return`. A map to return goes in brackets,
  `() => ({ a: 1 })`. It is the same kind of value as any other function, and neither
  has a `this` of its own.
- Parameters support **default values** (`name = "Hello"`), evaluated lazily
  per-call in the function's own scope (so a default can reference an
  earlier parameter or an enclosing binding). Defaults are *not* required to
  trail all non-default parameters — the parser does not enforce an
  ordering.
- A parameter can be a **pattern**, `({ x, y = 0 }) => x + y`, which takes the argument
  apart (§8.3).
- The **last** parameter may be a **rest parameter** (`...numbers`): it
  collects every argument from its position onward into a list, always a
  list even when nothing was left to collect (an empty one, never absent). A
  rest parameter cannot have a default — it is always optional on its own —
  and a `...` earlier than the last parameter is a syntax error.
- **Spread** (`...expr`) expands a list's elements in place at a call
  site (`f(...args)`, alongside ordinary arguments: `f(1, ...rest, 2)`) or
  inside a list literal (`[...a, ...b, 1]`). `expr` has to evaluate to a
  list; spreading anything else is a type error. In a map literal,
  `{ ...a, b: 1 }`, it has to be a map, and of two entries with one key the later
  counts. A key in brackets, `{ [kind]: 1 }`, is worked out: `kind` alone is
  the word. A pattern has no such keys. Written anywhere else (`x = ...list`), `...` is a syntax
  error rather than a value.
- **Types** stand after a `:`, after a parameter, after the brackets for
  what the function gives back, after a field (§8.8), and after a variable where it is
  declared. Each is optional, and what has none takes any value.

  ```ghost
  function aim(at: Enemy, power: number = 1, ...tags: string): boolean { … }
  let half = (n: number): number => n / 2;
  ```

  A type is one name or several with `|` between them, and a `?` after the last lets it be
  `null` as well. The names are `null` (only alone), `boolean`, `number`, `string`, `list`,
  `map`, `function`, `date` and `duration`, which always mean what `type()` calls that, and
  otherwise classes, traits, interfaces and enums, which a value fits if `is` says so. Names
  are looked up when the function is called, so a class may be declared further down. One
  that nothing declares is a `Name` fault before the program runs.

  A type can also say what is in a value, or which value it is:

  | Type | Takes |
  |---|---|
  | `list<T>`, `Set<T>` | A list or a set with only values of type `T` in it. An empty one fits |
  | `map<K, V>` | A map whose keys are all a `K` and whose values are all a `V` |
  | `{ x: T, y: U }` | A map with these keys, and maybe others. A key that is missing counts as `null`. An instance is no map |
  | `"text"`, `-1`, `0.5`, `true` | A value that is equal to it, so `1` takes `1.0` |

  - What is in a value is looked at whenever the value is checked, all of it. The value does not
    remember: a `push()` that breaks the type is not noticed until the list is checked again. A value
    can be inside itself. Where several types with parts fit the same kind of value, each is tried, and what
    is nested in more than 400 of those is taken to be right.
  - The report names what is wrong: `` `order` to be an `Order`, but `order.lines[1].count` is a string, not a number ``.
- **`type Name = …;`** gives a type a name of the program's own. It is a statement and declares `Name` in its block as
  `class` does: it can be exported, and be used in functions above it. It can name itself inside of its parts, but `type A = A;`
  is a syntax error. The name can be used wherever a type stands, and on the right of `is`. It is a value of its own
  kind (`type(Name)` is `"type"`) that can be compared and be the key of a map, but has no members, and can't be extended,
  implemented, used or made. `type` is a name everywhere else, so the function `type()` is untouched.
- **What a type is checked for:**
  - A variable is checked at its first value and each time it is assigned, whoever does so: a function
    inside, `+=`, `++`, `ghost.execute()`. The assignment does not happen if the value does not fit. One without a first
    value has to take `null`. The type of a pattern is that of the whole value, and the names in it have
    none of their own. The variables of a loop are checked in each round.
  - An argument is checked when the function is called, defaults where they are worked
    out, and each argument of a rest parameter by itself. The type of a pattern is that of
    the whole argument. A `Type` fault points at the call. Assigning to a parameter later is not checked.
  - What is given back is checked by `return`. A function that gets to its end gives back
    `null`, which its type has to allow. Constructors and setters have no type.
  - Nothing is converted. A parameter with a `?` still has to be given, unless it has a
    default.
  - A default that can never fit is reported before the program runs, and so is the first
    value of a field or a variable, and what is assigned to a variable.

  `docs/types.md` is the page for the documentation site.
- **Tags**, `<Card title="A">…</Card>`, are calls as well (§8.13).
- User-defined functions and methods get the same **missing-argument
  checking** every library function already has: a
  call that leaves a required parameter unbound is an `Argument` fault
  naming the call (`` `foo()` expects at least 2 arguments, got 1 ``), the
  same as a library call — no frame is added, since the call never got the
  chance to start running. A parameter with a default is optional; a rest
  parameter has no upper bound and doesn't count toward the minimum. There
  is no maximum for any function: a call may pass more arguments than a
  function declares parameters for, and the extras are silently dropped, so
  a function only has to name the parameters its body actually uses (a
  `list.map` callback can be `(item) => ...` without also declaring the
  index and list every call passes).
- **A recursion that never ends** is a `stack overflow`, which can be caught, after some
  thousands of calls. It never takes the host down.

### 8.8 Classes, Traits, and Interfaces

`docs/classes.md` introduces these one at a time.

```ghost
interface Drawable { draw(canvas); }

trait Loud {
    speak(); // whoever uses it has to have this

    shout() { return this.speak().toUpperCase(); }
}

abstract class Animal implements Drawable {
    static count = 0; // belongs to the class
    legs = 4;         // worked out for each instance

    constructor(readonly name, private secret = null) {
        Animal.count += 1;
    }

    speak(); // no body: a subclass provides it

    get title() { return `${this.name} on ${this.legs} legs`; }
}

class Dog extends Animal {
    use Loud;

    speak() { return "woof"; }
    draw(canvas) { canvas.text(this.title); }
}

new Dog("Fido").shout();    // WOOF
new Dog("Rex") is Drawable; // true
```

- **`class Name [extends Parent] [implements A, B] { ... }`** extends one class
  and implements any number of interfaces.
- **`trait Name { ... }`** declares members to share, and **`use A, B;`** in a
  class body takes them in. What the class declares itself goes first, then the
  first trait that has the name, then the parent. A trait has no static members.
- **`interface Name [extends A, B] { ... }`** lists methods without bodies. A
  class or trait that implements it has to have each of them, public and content
  with as many arguments as the interface names. They can be inherited or come
  from a trait.
- **`abstract class Name { ... }`** can leave methods without a body, as
  `area();`, and has no instances of its own. A trait can leave some out too. A
  class that is not abstract and lacks one is a fault where it is declared, which
  names all that are missing and what asks for them.
- **`value is Type`** is true for the class of an instance, its superclasses, its
  traits, and every interface those implement. It is false for any other value. It
  binds as `<` does, so its opposite is `!(value is Type)`.

**Fields.** An instance has the fields its class declares, always all of them:

- in the body: `legs = 4;`, or `legs;` for one that starts as `null`. The value is
  worked out for each instance, the parent's fields first and a trait's before
  those of the class that uses it, all before the constructor runs;
- by a constructor's parameter marked `public`, `private` or `readonly`, which
  sets the field before the body runs;
- by `this.name = ...` in the constructor itself, though not in a function in it,
  and not by `+=`.

Reading or assigning any other name is a `Property` fault. For names that are only
known at run time there are maps.

**Types.** A field, a parameter and what a method gives back can have a type (§8.7).

- `health: number = 100;` holds for every assignment, whoever makes it. Without a value,
  one that cannot be `null` has to be assigned by the constructor whichever way that goes,
  and it cannot be static or in a trait. A parameter that becomes a field gives it its type.
- A method that takes the place of another, or does what an interface or an abstract class
  asks, may take more than that and give back less, not the other way round. A field keeps
  the type it has in a parent or trait, except that a `readonly` one may be narrower. What
  has no type goes with everything. Anything else is a `Type` fault where the class is
  declared.

**Members.**

- Everything is public. `public` can be written, and says what is already so.
- **`private`** members can be used by the code between the braces of the class or
  trait that declares them, on any instance, and by text that such code gives to
  `ghost.execute()`. Subclasses cannot use them, and cannot have a member of the
  same name either, so that one name in an object means one thing. A private
  constructor leaves it to the class to make its instances.
- **`static`** members belong to the class: `Dog.count`, or `this.count` in a
  static method. Subclasses inherit them, and an inherited static field is the
  same field. They are worked out once, in order, when the class is declared.
- **`readonly`** fields can be assigned by their own value and by the constructor of
  the class that declares them. A list in one can still change.
- **`get name() { ... }` and `set name(value) { ... }`** run when the property is
  read or assigned. With only one of them, the other use is a fault. A subclass can
  replace one and keep the other.
- **A name is a field, a method or a getter and setter, not two of them,** in one
  body or together with what is inherited. Static members are apart from the rest.
  One body declares it once: a second field or method of the name is a syntax error.
- `public`, `private`, `static`, `readonly`, `get`, `set`, `abstract`, `interface`,
  `implements` and `is` are ordinary names wherever they could not mean this.
- **`constructor(...)`** is a method with a name of its own. A class without one
  inherits it. It always gives the instance, whatever it returns, and does not call
  the parent's by itself: that is **`super(...)`**, short for
  `super.constructor(...)`. It can only be called by a constructor itself, not by a
  function in one, and does nothing if the parent has no constructor.

**`toString()`** is used wherever an instance is shown: by `console`, templates,
`join()`, `format()`, and lists and maps that hold it. It has to answer a string.
JSON does not use it.

**`this` and `super`.**

- **`this`** is the instance, or the class in a static method. A function written in
  a method shares it, and a method read as a value keeps it. **`super`** looks for
  members from the parent of the class that *declared* the running method, not of
  the class of the instance, which is what keeps an inherited method from finding
  itself. Outside a class both are name errors.
- **A method is a member, not a name in scope.** A method is reached as
  `this.method()`; a bare `method()` is a `Name` fault with a help line that says so. Nor does a member hide anything: with `math` imported,
  a class can have a method `math()` and its other methods still read the module.
- Instances are made by **`new Name(args)`**; `Name.new()` is rejected with a message
  that points at the right spelling. In a static method, `new this(args)` makes one
  of whichever class it was called on.
- `Name` can be dotted (`new shapes.Circle(1)`, §8.9), and calls and property reads
  can follow directly (`new Point(1, 2).add(other)`).

**Enums.** `docs/enums.md` introduces them.

```ghost
enum Suit implements Named {
    Hearts = "H", Spades = "S"; // a `;` only if something follows

    label() { return this.name.toLowerCase(); }
}

Suit.Hearts.value; // H
Suit.from("S");    // Suit.Spades
```

- An enum has at least one case. They are separated by commas, and one may follow the
  last. No two have the same name or the same value.
- **The value** is a string or a number that is written out, and the name of the case
  if there is none.
- **A case** is an instance of the enum, made when the enum is declared, and the only
  one with that name. It has the readonly fields **`name`** and **`value`**. `==`
  compares cases by identity, `is` takes the enum for a type, and a case can be the
  key of a map. It is shown as `Suit.Hearts`, and `json.encode()` writes its value.
- **`Suit.cases()`** is a new list of all cases in order. **`Suit.from(value)`** is the
  case with that value, or `null`.
- After the cases there can be methods, getters, setters and static methods, private
  ones too, and it can implement interfaces. There are no fields, constructor or
  traits, `new` cannot make another case, and nothing can extend an enum.
- A case that does not exist is a `Property` fault, which suggests a near one.
- `type()` answers `enum` for an enum and `instance` for a case. `enum` is an ordinary
  name wherever no name follows it.

### 8.9 Modules and Imports

Two things can appear on the right of an `import`, told apart by scheme, and a third is to come:

```ghost
import "helpers";                         // a .gs file, whole-file import for side effects
import { add, subtract } from "math_ext"; // named imports from a .gs file
import { add as plus } from "math_ext";   // aliased
import * from "math_ext";                 // everything

import "ghost:math";                   // the whole standard library module, bound to `math`
import "ghost:math" as m;              // aliased
import { pi, sqrt } from "ghost:math"; // named imports from the standard library

import "lumen:font";               // an embedding host's own scheme, resolved the same way
import { load } from "lumen:font"; // named imports work identically for any scheme

import { Audio } from "lumen:audio"; // a class exported from a module works the same way too
new Audio("path/to/file.mp3");       // `new` on it works exactly like a Ghost-defined class

import image, { Spritesheet } from "lumen:image"; // JS-style: `image` *and* `Spritesheet`, one statement
image.something();                                // the whole module, same as `import "lumen:image" as image`
new Spritesheet("sheet.png");                     // the named export, same as `import { Spritesheet } from ...`
```

**File imports** (any other string) name a `.gs` file:

- A path counts from **the file that imports it**, and if nothing is there, from the program that was
  started. Under `ghost test` the folders around the test are looked through as well.
- A file is run **once**, however many others import it.
- **Files that import each other in a circle** are an `Import` fault that names them.
- A file that can't be read as a program, or fails, is a failure of the `import`, whose trace
  says which import brought it in.
- A file offers only what it marks with `export`, as in TypeScript:
  `export let x = 1;`, `export const`, `export function`, `export class`,
  `export trait`, `export interface`, `export enum` and `export { a, b as c };`. What a file imports it can
  export as well, in a second statement. There is no `export default`.
- `import { name } from "..."` for a name the module does not export suggests
  the nearest name it does, the same typo-correction machinery used
  everywhere else (§8.11).
- `import helpers, { greet } from "helpers"` binds `helpers`, with everything the file exports, and
  `greet` in one statement.

**Imports with a scheme** name a module by a word and a `:` in front, `"ghost:math"`. A word is two letters or
more, so that the drive of a path on Windows is none. `ghost:` is the standard library, all of which has to be imported but for what §9.1 lists. A host adds
schemes of its own (§10.3), such as `lumen:`, and their modules work the same way.

- `import "scheme:name"` binds the module by its name, or by another after `as`.
- `import { pi } from "ghost:math"` binds functions, properties and classes by themselves. A property is
  read once, when it is imported. `import * from` binds all that the module has.
- `import name, { a, b } from "path"` does both, and `import name, { * } from "path"` as well. Names always stand in
  braces: `import a from "path"`, which JavaScript takes for a default import, is a
  syntax error that gives both ways to write it.
- A name registered under exactly one scheme, written bare with no import
  (`math.pi` with no import at all) is reported as a `Name` fault with help
  naming the exact import to add, not a generic "did you mean" — see §8.11.
- Misspelling the module name itself (`"ghost:mathh"`), or a name inside the
  `from` form the module does not actually export, gets the same
  nearest-match suggestion as every other unresolved name in Ghost (§8.11).
- A scheme that there is not is an `Import` fault of its own.

**A path that begins with `@`** is the name of a package, `"@vendor/package"`, of a file in one,
`"@vendor/package/name"`, or a shorter name that a program gives to one of these, `"@name"`. Ghost can't install packages yet, so importing one is an `Import` fault, also if a file
of the program has that place: a later `1.x` can then add them without changing what any program means. A folder of
one's own whose name begins with `@` is reached by `"./@name/file"`. A `:` always means what the program that runs
Ghost brings along, so packages and modules of a host can't get in each other's way.

### 8.10 Template Literals

```ghost
let count = 3;
`there are ${count} item${count == 1 ? "" : "s"}`;
```

Backtick strings interpolate `${expr}` (any expression, including nested
template literals). Each interpolated value is converted with that value's
text, the same that `console.log` and `format()` show, so no type needs an explicit
`.toString()` to appear cleanly in a template. This is deliberately kept
separate from `+`: `"count: " + count` (mismatched types) is still a type
error; the template literal is the fluent way to build a mixed-type string,
not a loosening of what `+` means.

### 8.11 Error Model

A failure ends the program with a report, unless the program catches it. `docs/errors.md` is the page for the documentation
site, and `conformance/cases/catching.cases` has a case for each rule here.

- **`try { … } catch (error) { … }`**: if anything in the first block fails, the rest
  of it is skipped and the second runs, however many calls down the failure was.
  `(error)` may be left out. The value is that of the last statement of the block that
  ran to its end. A `try` costs next to nothing until something fails.
- **Variables keep what they had.** An assignment whose value could not be worked out
  changes nothing.
- **`throw error`** fails with an instance of `Error` or of a class that extends it, and
  with nothing else. It is an expression that never gives a value, so it can stand in
  one side of `? :`.
- **`Error`** is a class that needs no import. `new Error(message, cause = null)` wants
  a string, and an error or `null`. It has `message`, `cause`, `kind`, which is what the
  report begins with (`"type error"`; for the program's own errors the name of the
  class, or `"error"`), and `report()`, the whole report as text. None of them can be
  assigned to. As text an error is its kind and message.
- **What fails in Ghost itself is caught as an `Error`** whose `kind` tells which sort it
  is. That includes `stack overflow`, a module that could not be imported, and syntax
  errors in what `ghost.execute()` is given.
- **A place and a call trace** are noted where an error is first thrown. Thrown again it
  keeps them, and the calls it then passes through are added. The report of an error
  with a cause ends with what caused it.
- **Not caught:** `os.exit()`, `ghost.abort()`, the host stopping the program, and bugs
  in Ghost.
- **There is no `finally`**, and `catch` gets every error: `if (error is SaveError)`
  chooses, and `throw error` passes on the rest.
- **`assert condition;`** goes on if the condition counts as true and fails with an
  `"assertion error"` if not, which can be caught like others. The conditions that `and`
  joins are asserted one after the other, and `!` turns around what is asserted, so that
  the message is about the part that did not hold. It says what the values were: what is
  on the left of a comparison, or of an `==` whichever side is not written out. Of two
  lists or maps it gives the path to every place that differs, five at most and how many
  more there are, and of texts the first line that does. It is a statement, always runs,
  and evaluates everything once.

Every fault carries:

- a **`Kind`** — one of `Syntax, Name, Type, Argument, Index, Value,
  Property, Import, System, Overflow, Thrown, Assertion, Internal` — chosen to say what *sort* of mistake
  it is, never a generic "runtime error";
- a **position** (file, line, column, width) so a report can underline the
  exact offending text;
- an optional **`Help`** — what to do next, not a restated explanation;
- a **call trace**, the calls that were running. Those that repeat are folded up;
- and, for a `Name`/`Property`/unresolved-import error, an automatic
  **"did you mean `x`?"**, out of all the names that could stand there, also those that other
  languages have for the same thing.

One renderer turns every fault into a report:

```
type error: can't add a number and a string
 --> example.gs:4:21
  |
4 |     return subtotal + label;
  |                     ^
  |
  = `subtotal` is the number 24
  = `label` is the string "each"
  = in total(), called at example.gs:9:1
  = help: put it in a template
  = write: return `${subtotal}${label}`;
```

That is what a file or a pipe gets. A terminal gets the same facts in colour, with the values
under the code they came from. A report says what the values were, where a `null` came from when
that is certain, and the corrected line when it is known.

**Nothing takes the host down.** A mistake in Ghost itself is caught as well, and reported as an
`Internal` fault that asks to be told of it.

### 8.12 Waiting

`docs/waiting.md` and `docs/generators.md` are the pages,
`conformance/cases/waiting.cases` and `yielding.cases` have the cases.

```ghost
import { wait } from "ghost:timer";

async function cook(dish) {
    await wait(20);
    return `hot ${dish}`;
}

const [soup, tea] = await Promise.all([cook("soup"), cook("tea")]);
```

- **`async`** stands before `function`, before a short function, and before a method, after
  `static` if it is that. Constructors, getters and setters can't be `async`. A call checks its
  arguments, runs until the function has to wait, and answers a **promise**.
- **`await value`** gives what a promise comes to, and any other value as it is. It binds like
  `-` before a value: `await a.b() + 1` is `(await a.b()) + 1`. It can be used in an `async`
  function and at the top of a file, and not in defaults or the first values of fields. A
  promise that is settled is not waited for: the function goes on at once.
- **`return`** in an `async` function waits for a promise it is given, so a promise never comes
  to another promise.
- **One thing runs at a time.** Others go on only at an `await`, in the order in which what
  they waited for was settled.
- **A promise** is an instance of `Promise`. `new Promise()` makes one for the program to
  settle, once, with `resolve(value = null)` or `reject(error)`, which answer whether it was
  this call that settled it. Those of `async` functions can't be settled this way.
  `Promise.all(promises)` answers a list, or a map with the same keys, once all are done, and
  fails with the first that fails. `Promise.race(promises)` comes to whatever the first one
  does. Both take values that are no promises. There is no `then`.
- **Stopping.** `promise.stop()` settles a promise with `null` and answers whether it was open.
  The function it is of stays where it waits; one that is running ends at the next `await` of a
  promise, and what it fails with before that is a fault of the program. What it waits for is
  stopped in turn, unless something else waits for that as well, it is running, or the program
  or a class of its own made it with `new Promise()`. `Promise.all()` and `Promise.race()` pass it
  on to what they were given in the same way. A timer that is stopped no longer keeps the program
  going, and what a thread is working on is not heard of any more. `isDone` is whether a promise is
  settled.
- **Failing.** What an `async` function fails with is raised at each `await` of its promise.
  The trace has the calls that waited, as "awaited at". If nobody has waited for it, the failure
  is reported and ends the program: at once if the answer of the call was thrown away, and
  otherwise when nothing in the program can reach the promise any more, at the latest when the
  program is over. A server reports it and goes on.
- **The end of a program** is when nothing runs, no time is waited for and no work is being
  done. If the program itself still waits then, that is a `Value` error at its `await`.
- **Imports.** An `await` at the top of an imported file makes the importing file wait as well.
  In a file that is imported inside a function, and in the text of `ghost.execute()`, it is a
  `Value` error.
- **Types.** The type after the parameters is that of what `await` gives.

**`yield value;`** makes the function it is in a **generator**: a call answers an instance of
`Generator` and runs nothing yet. `for … in` and `...` take its values, and so does `next()`,
which answers `null` after the last one. `isDone` is whether there was a last one. The function
runs up to each `yield` and stays there until it is asked again. `yield;` gives `null`. It is a
statement, `return` can have no value in such a function, and an `async` function can't
`yield`. The type after the parameters is that of each value.

### 8.13 Tags

`docs/tags.md` is the page, `conformance/cases/tags.cases` has the cases.

```ghost
function Card({ title, stars = 0, children }) { … }

<Card title="Frost" stars={3}>slows {kind} down</Card>;
Card({ title: "Frost", stars: 3, children: [`slows ${kind} down`] }); // the same
```

- A `<` begins a tag where a value can't end before it, and where a line ends after the `}` before it,
  if a letter, `_` or `>` follows at once. Everywhere else it compares.
- **A tag is a call** of the function it names, `<Card>` or `<ui.Card>`, with one argument: a map of its
  attributes. It is worked out from left to right, the function first.
- **An attribute** is `name={value}`, `name="text"` as a string is written, `name` for `true`, or `{...map}`. Of two with
  one name the later counts. Any word can be a name, also with `-` and `:` in it.
- **`children`** is a list of what is between the tag and its end. It is not there if nothing is written
  between them. `null` is left out, and the items of a list are children by themselves.
- **Text** is taken as it is, without escapes; `{` and `}` are written `{"{"}` and `{"}"}`. Where a line ends in it
  there is one space, and blanks around a text that have the end of a line in them are left out.
- **What touches,** with no end of a line between, is one child if any of it is a text, or a string
  or template in braces. If all of that is text, numbers and booleans, on one line each, it is one string, as a
  template makes it. Otherwise it is a list, which whoever draws it puts on one line.
- Between `{` and `}` is one expression, or nothing but remarks. `if` gives `null` without an `else`. A loop
  there is a `Syntax` error.
- **`<>…</>`** is that list of children by itself, without a call.
- **After `return`** a tag has to be in brackets, and after `=>` if it takes up several lines.
- **What a function doesn't take is an `Argument` error** that points at the attribute: for a function with one
  parameter that is a map pattern without a rest, and for one without parameters. So are children that
  a function has no `children` for. What comes from `{...map}` is not looked at.
- A tag that names a class is a `Type` error: what keeps something is made with `new` and put in as a value.

**Elements.** A tag that begins with a small letter is an element of HTML and calls nothing. `docs/html.md` is the
page, `conformance/cases/html.cases` has the cases.

- It makes a value of the type `html`, which is `Html` where a type is written. That is no string, and has only
  `toString()`. `new Html(text)` makes one of text that the program vouches for. Two are equal if their text is.
- **Every value that is put in is escaped** for the place it is in, but for `Html`: between tags, in an
  attribute, in a `<script>` as JSON, in a `<style>`. In an attribute that leads somewhere, an address with `javascript:`
  or `vbscript:` gets `unsafe:` in front.
- Between tags stand strings, numbers, booleans, dates, `Html`, lists of these, and instances by their
  `toString()`. `null` is nothing, any other value a `Type` error.
- An attribute that is `null` or `false` is left out, and one that is `true` has only its name, except for
  those that begin with `aria-` or `data-` and `draggable`, `spellcheck` and `contenteditable`, where it is written. `class` takes a list, and `style` a map.
- An element that HTML does not have is a `Name` error before anything runs, unless its name has a `-`. An attribute of
  React's, such as `className`, is an error that names the right one.
- What touches in the program touches on the page, and what stands on a line of its own does so there. `<html>` has its
  `<!DOCTYPE html>` before it.

---

## 9. Standard Library Reference

**[`docs/reference`](docs/reference) has every module and every kind of value**, one page for each, with
what each function takes, does and answers. It is part of this specification: a test compares it with the
library in both directions and runs its examples. Here are the rules that hold for more than one function.

- **Arguments are checked.** Too few, too many or one of the wrong type is an `Argument` fault that names the call:
  `` `math.sqrt()` expects 1 argument, got 0 ``. One of the right type that makes no sense, such as a
  negative count, is a `Value` fault.
- **Options come in a map.** One that a function doesn't have is an `Argument` fault, and `null` is as good as none.
- **A place outside is `null`, a range outside is a fault.** `list[i]`, `map[key]`, `text[i]`, `pop()`, `first()`
  and `removeAt()` answer `null` for what is not there, and `charAt()` an empty string. `slice()` and `fill()` are an `Index`
  fault if one of their ends is outside, because an answer that is too short would go unnoticed. `take()` and
  `drop()` take a count, not a range, and any will do.
- **What changes a value and what makes a new one** can be told from the name: `push`, `pop`, `shift`, `unshift`, `insertAt`,
  `removeAt`, `set`, `add`, `remove`, `append` and `write` change it; everything else leaves it as it is.
- **Texts are counted in characters**, not in bytes, by everything that takes or answers a place or a length.
- **A function that is given** to `map`, `filter` and the like gets the item and its place. It takes as many of them as it
  names. If it fails, so does the call.

### 9.1 What's Global

`console`, `type`, and the classes `Error` (§8.11), `Promise`, `Generator` (§8.12), `Set`, `Bytes`, `Pattern`
(§9.2) and `Html` (§8.13) need no `import`. Everything else in the standard library does (§8.9).

They are ordinary names, though. A program can declare a `type` or a `Set` of its own, which then is what the name
means wherever that is in scope. `Set`, `Bytes`, `Pattern` and `Html` can't be
extended.

`type(value)` answers the name of a value's type (§8.2). There is no `print`: `console.log()` is the one way to write
a line.

### 9.2 Values

- **Numbers** have the operations of `math` that read well on a value, such as `n.round(2)`, `n.clamp(0, 10)` and
  `n.isEven()`, and both agree for every number. `round()`, `floor()` and `ceil()` of a whole number are that number.
- **Strings** never change. The text is always before the dot and the pattern in the brackets: `text.find(pattern)`. What
  searches takes a `Pattern`, or a string that is read as one; `replace()`, `split()` and `contains()` take a string as
  it is. Patterns are those of Rust's `regex`, which take time in proportion to the text, whatever it is; they have no
  look-around and no back references.
- **Lists** are sorted without a function only if they are all numbers, all strings or all dates. Sorting keeps the order
  of what is equal, and makes a new list.
- **Maps** keep the order in which keys were first added. A key is a string, a number, a boolean, a date, a case of an
  enum, or an instance or a class as itself.
- **Sets** hold what can be a key of a map, each once, in the order they were first added. `new Set()`, `new Set(list)` and
  `new Set(set)`, which copies.
- **Bytes** are `new Bytes()`, `new Bytes(size)` with zeros, `new Bytes(list)` or `new Bytes(bytes)`, which copies. What is put
  in has to be a whole number from 0 to 255: nothing is cut to fit. Writing past the end makes room.
- **Matrices** *(since 1.1)* are rows and columns of decimals, and come from `ghost:math` as `Matrix`:
  `new Matrix(rows, columns)` with zeros, `new Matrix(list)` or `new Matrix(matrix)`, which copies. The last argument is the form, `float64` if there is none, or
  `float32`. Operators and the functions of `math` go by the rules of lists, and one of the sides may be a list or a number.
  The answer has the form of the matrices in it, and two forms together are a type error. A boolean becomes 1 or 0. A matrix
  never grows, `matrix[row]` is a type error, and two are equal if their size and numbers are.
- **Dates** never change and have only `toString()`; everything else is in the module `date`. They can be compared
  with `<` and `==`, which is about the instant and not the zone, and not added up.
- **Durations** are years, months, days, hours, minutes and seconds, each kept by itself, because a month has no fixed
  length. They are equal if all six are. Which of two is longer has no answer without a day to begin from, so there is
  no `<`.

### 9.3 `console`

`log()`, `info()`, `warn()`, `error()` and `write()` show any number of values with a space between them, as a template would. `warn()`
and `error()` go to standard error, which is where reports go, so that what a program prints
can be read by another without them. A host that has not said where reports go gets them with the rest,
and an app that has the terminal shows them above itself.

### 9.4 `math`

- **Everything works on lists as well** (§8.4): `math.sqrt()` takes a number, a list or a list of lists.
  Statistics such as `sum()` and `median()` take numbers, a list or a list of lists.
- **They take a `Matrix` where they take a list** (§9.2), and answer one where they answer a list. `math.shape()` answers a list all the same.
- **Whole numbers stay whole** where the result is one: `math.pow(2, 10)`, `math.factorial(10)`. `factorial()`, `combinations()`
  and `permutations()` answer a fraction where a whole number is too small for the result.
- Angles are in radians. A matrix that can't be inverted is a `Value` fault, not a list of `NaN`.

### 9.5 `date`

- **A date is an instant and a zone** to read it in, which is UTC unless the program says otherwise. Comparing is about the
  instant. `year()`, `format()`, `startOfDay()`, `isWeekend()` and all that asks for a place in a calendar read
  it in its zone.
- **The zone of the computer is never used**, so that a program does the same everywhere. Zones go by their names, such as
  `America/New_York`, and their history is part of `ghost`.
- `ofInZone(…, zone)` reads a clock on a wall in that zone. `inTimeZone(date, zone)` is the same instant, read elsewhere.
- **A month more** is the same day of the next month, or its last: 31 January and one month is 28 or 29 February.
  Days, weeks, months and years keep the time on the clock when daylight saving begins in between; hours,
  minutes and seconds are always that long.
- `differenceInDays()` and its like are cut off towards zero. `durationBetween(a, b)` is what `addDuration(b, …)` needs to
  get back to `a`.
- A week begins on Sunday, and `weekday()` is 0 for it.
- **Patterns** of `format()`: `y` year, `M` month (`1`, `01`, `Jan`, `January`), `d` day, `E` day of the week, `H` and `h` hour, `m` minute, `s`
  second, `a` AM or PM. Anything else stands for itself.

### 9.6 `random`

`random.seed(n)` makes everything that follows the same in every run. A host can do so too.

### 9.7 `os` and `timer`

`os.exit(code)` ends the program there and then, and nothing catches it. `os.sleep()` stops everything;
`timer.wait()` is what lets the rest of the program go on (§8.12).

All times of `timer` are in milliseconds, with a fraction if need be. A negative one, `NaN` or one too large is a
`Value` error. `conformance/cases/stopping.cases` has the cases.

- `after(milliseconds, act)` comes to what `act` answers. A call that is a statement of its own is reported as soon as it
  fails, as one of an `async` function is.
- `every(milliseconds, act)` calls `act` after each such time, until it is stopped or `act` fails. It waits for what `act`
  answers. A call that is late moves those after it only if the next is due already, and none is made up for.
- `now()` is how long the program has been running, by a clock that never jumps.

### 9.8 `file`

Paths count from **the folder of the program**, not from the one it was started in, which `os.folder` is. `delete()` never removes a
folder that has something in it. There is no reading in parts: a file is read as a whole.

### 9.9 `path`

Works on the text of a path and never looks at a disk. It uses the separator of the system.

### 9.10 `json` and other formats

`json.encode()` takes a list or a map, writes dates as their text, sets as lists and a case of an enum as its value, and asks an instance
for `toJson()`. `Bytes` are a type error. `json.decode()` wants a list or a map at the top.

The others are named after what they read, and have `encode` and `decode` as `json` has. Text that can't be read is a
`Value` error that says where.

**`ghost:toml`** (TOML 1.0, and times without seconds as in 1.1)

| Method | Arity | Behavior |
|---|---|---|
| `decode(text)` | 1 | A `map`. A day, with or without a time, is a `date`, in UTC if it names no zone; a time alone a `string`. A whole number that does not fit 64 bits is an error. |
| `encode(map)` | 1 | Keys first, then a `[table]` for each map and `[[table]]` for each map in a list with nothing else in it. `null`, bytes, and what contains itself are errors. |

**`ghost:csv`** (RFC 4180, and any end of a line)

| Method | Arity | Behavior |
|---|---|---|
| `decode(text[, options])` | 1–2 | A `list` of a `map` for each row, whose keys are the first row; all values are strings. Options: `hasHeader` (`true`), without which each row is a `list`, and `separator` (`","`). Empty lines are skipped. Two columns with one name, and a row with more or fewer values than the first, are errors. |
| `encode(rows[, options])` | 1–2 | Of maps, whose keys are the first line, or of lists. Lines end with `\n`. Option: `separator`. A `null` or missing value is empty. |

**`ghost:url`** (RFC 3986)

| Method | Arity | Behavior |
|---|---|---|
| `encode(text)` / `decode(text)` | 1 | One part of an address, with everything escaped but letters, digits and `-._~`. |
| `parse(address)` | 1 | A `map` with `path` and `query`, and with `scheme`, `user`, `password`, `host`, `port` and `fragment` if they are there. `query` is a map, in which a name that is there several times has a list. `path` and `fragment` stay as written. |
| `build(parts)` | 1 | The way back. |
| `join(base, address)` | 2 | What a relative address means at `base`. |

**`ghost:base64`**: `encode(content)`, `encodeForURL(content)` (with `-` and `_`, and no `=`), and
`decode(text)`, which reads both and answers `Bytes`. **`ghost:hex`**: `encode(content)` and
`decode(text)`. `content` is a string or `Bytes`.

### 9.11 `http`

Import: `import "ghost:http"` (§8.9).

`docs/web.md` is the page, `docs/reference/modules/http.md` and those of its
classes have every member, and `conformance/cases/serving.cases` the cases.

| Name | What it is |
|---|---|
| `Route` | `get`, `post`, `put`, `patch`, `delete`, `options` `(path, answer)`, `group(options, routes)`, `resource(path, controller)`, `files(path, folder)`, `middleware(...functions)`, `error(answer)`, all static |
| `listen(port[, options])` | Opens a server and answers at once with a `Server`: `host`, `port`, `url`, `stop()`. Options: `host` (`"localhost"`), `maxBody` (16 MiB), `compress` (`true`), `certificate`, `key` |
| `stream(function[, options])`, `Stream` | A `Response` that a function writes while it is sent: `write()`, `isOpen`, `untilClosed()` |
| `events(function[, options])`, `EventStream` | The same for events that a server sends: `send()`, `isOpen`, `untilClosed()` |
| `socket(function[, options])`, `Socket` | A `Response` after which both sides send messages: `send()`, `read()`, `eachMessage()`, `stop()`, `untilClosed()`, `isOpen`, `status`, `reason`, `protocol`. Options: `protocols`, `origins` |
| `connect(url[, options])` | A promise of a `Socket` to another server. Options: `headers`, `query`, `protocols`, `timeout` |
| `fetch(url[, options])` | A promise of a `Response`. Options: `method`, `headers`, `query`, `body`, `form`, `timeout`, `follow`, `stream` |
| `simulate(method, url[, options])` | A promise of what the routes answer, without a network |
| `Request`, `Response`, `Upload` | What is asked, what is answered, and a file in a form |
| `abort(status[, message])`, `HttpError` | Ends a request with a status |
| `redirect(url[, options])` | A `Response` that leads on, with 303 |

- **A path** has parts that are written out, `{name}` for any one part, and `{...name}` at its end for all that is left.
  Which of two routes counts is not a matter of their order: at each `/` a part that is written out goes before a
  name, and that before the rest. What the names stand for is decoded and given to the function after the request.
- **Each page has one address.** `//`, `.`, `..` and a `/` at the end are answered with a 308 to the address without
  them, if there is a route. An address in which one of these is escaped to hide it is a 400.
- A path with other methods only is a 405 with `Allow`. `HEAD` is answered as `GET` is, without the body.
- **What a function answers** is a `Response`, or what one is made of: a string is text, `Html` or a list with some
  is a page, `Bytes` are bytes, `null` is nothing with a 204, and all else is JSON. An instance is JSON by its method
  `toJson()`, which `json.encode()` asks for as well.
- **An answer in pieces** is that of a generator, of `stream()` and of `events()`. A piece is a string, `Html`, a
  list with some, or `Bytes`, `null` is nothing, and a generator may also give a promise of one. The first says what type
  it all is, unless a header does. If that is a tag it is a page, in which every string is escaped as in a tag. The first
  of a generator is worked out before the headers are sent, and so is all that the function of
  `stream()` does before it writes and that of `events()` before it waits: a fault there is answered as any other. One
  that comes later is reported, and the connection cut, so that nobody takes the part for the whole.
- **`write()` and `send()`** are promises that are settled once the piece is on its way: `true`, or `false` if nobody is
  there any more. The function goes on then, so that nothing is left half done. Only if it writes again, and has never
  asked for `isOpen` or `untilClosed()`, is it stopped as `promise.stop()` does it (§8.12). A server that stops waits for answers in pieces as for others,
  but ends those of `events()`. Events have a comment between them every 15 seconds in which nothing else is sent.
- **`HEAD`** of an answer in pieces has its headers without a length, and does not call the function of `stream()`. A client of
  HTTP/1.0 gets it without marks between the pieces, and its connection is closed at the end.
- **With `stream: true`** the `Response` of `fetch()` and `simulate()` is there with its headers. `read()` answers text that
  has come, `readBytes()` bytes, `readLine()` a line and `readEvent()` an event, a map with `event`, `data` and `id`; each
  is `null` at the end, and a `System` error if the connection was cut. `finish()` waits for all that nobody has read. Before
  that `text()`, `json()` and `bytes()` are a `Type` error. No more than 1 MiB is kept that nobody has read: the other side
  waits then. A `Response` that is whole can be read in the same way. One that a route answers is passed on in pieces.
- **A `Socket`** is a web socket (RFC 6455, version 13), as `socket()` gives it to its function and `connect()` opens
  it. A message is a string or `Bytes`; `send()` makes JSON of all else but `null`, which is an error. `read()`
  answers the next message, or `null` once the connection is over, however that came about. It never fails: `status`
  and `reason` say how it ended, 1006 if it was lost. `send()` answers as that of `events()` does, and to have read
  counts as having asked for `isOpen`.
- **A socket ends** with its function, with status 1000, or 1011 and a report if that fails.
  `stop([status[, reason]])` ends it from either side, with 1000 or a status from 3000 to 4999 and up to 123 bytes,
  and what is still to come is not read. A server that stops ends its sockets with 1001. The other side is asked every
  15 seconds whether it is there, and is lost after 40 without a word.
- **Who may have a socket.** A request that asks for none is a 426. One with an `Origin` that is neither the host of
  the request nor in `origins` is a 403, as browsers let every page connect to every server. A message has no more
  bytes than `maxBody`, or the socket ends with 1009. No more than 1 MiB is kept that nobody has read: the other side
  waits then. Messages are not packed.
- **`simulate()` with `socket: true`** asks as a browser would and answers the other side of the socket, or the
  `Response` if there is none.
- **Middleware** gets the request and `next`, and answers itself or with a promise of `next()`. That of every request
  comes first, then that of the groups from the outside in. A fault is an answer to the middleware around it, so
  `next()` never fails.
- **A fault** other than an `HttpError` is reported and answered with 500 and none of its words. The program goes on,
  and so it does after the fault of a promise that nobody waits for, as long as a server is open.
- **A program with an open server doesn't end.** Ctrl-C closes all of them, waits for the requests that have begun,
  and ends the program with status 0. When it ends otherwise, by a fault or `os.exit()`, everybody is hung up on.
- **Requests are answered in turns** on the one thread that runs the program, and others while one waits (§8.12).
- **Answers are packed** with gzip for whoever can unpack that, if they are text of any kind (JSON, scripts and pictures
  as SVG are too) and have 1 KiB or more, or come in pieces that are no events. A header `Content-Encoding`, or a
  `Cache-Control` with `no-transform`, says not to. A file of more than 8 MiB is sent as it is. `fetch()` asks for gzip and
  unpacks it, unless the program gives an `Accept-Encoding` of its own.
- **`https`** is spoken by a server that has a `certificate` and its `key`, both the path of a file in PEM. A
  certificate can be followed by those of whoever signed it. Files that can't be used are an error at once. Later they
  are looked at once a minute, and new ones taken if they belong together. TLS 1.2 and 1.3 are known. Whoever asks
  such a server for `http` gets a 400.
- **`fetch()`** keeps connections for more than one question, goes through the proxies in `HTTP_PROXY`,
  `HTTPS_PROXY` and `NO_PROXY`, follows up to ten redirects, and takes `Authorization` and cookies of the program to
  no other host. It trusts the usual authorities, or those in the file `SSL_CERT_FILE`.

#### `process`

Import: `import { run } from "ghost:process"`. `docs/process.md` is the page, `conformance/cases/processes.cases`
has the cases.

| Name | What it is |
|---|---|
| `run(program[, arguments[, options]])` | A promise of a `Result`: `code`, `isOk()`, `output`, `bytes()`, `errors` |
| `shell(command[, options])` | The same for a line that `sh`, or `cmd` on Windows, reads |
| `start(program[, arguments[, options]])` | Answers at once with a `Process`: `id`, `isRunning`, `write()`, `readLine()`, `eachLine()`, `finish()`, `stop()` |

- **Options** are `folder`, `env`, `terminal`, and for `run()` and `shell()` also `input` and `timeout`. In `env`, a
  `null` takes a variable away.
- **Arguments are a list** of strings and numbers, and never pass through a shell.
- **A program that fails is an answer.** A `System` error is that there is no such program, that it can't be started, or
  that its `timeout` has passed. One that a signal ended has 128 and that signal for a code.
- **A program begins** in `folder`, or in that of the program in Ghost. It is looked for in `PATH`, unless its name has a
  `/`: that counts from where it begins.
- **Stopping the promise stops the program**: it is asked to end, and made to five seconds later. When the program in
  Ghost ends, whatever it started is stopped too, and has one second for it. What such a
  program has started in turn is its own to stop.
- **Output is read as it comes** and kept. Of a `Process`, no more than 16 MiB that nobody has read; the program waits
  then until some of it is. A line that `readLine()` waits for may be longer.
- **With `terminal: true`** it has the terminal of this program, and `output` and `errors` are empty. An app lends it,
  everything in it stands still meanwhile, and Ctrl-C is for the other program alone.

### 9.12 `ghost`

`ghost.execute(code)` runs text as a program that sees the names around the call, and whose own mistakes are failures of that
call. `ghost.abort(reason)` ends the program with a `Value` error that nothing catches; `null` as a reason
does nothing. `ghost.version` is the version.

### 9.13 `test`

Import: `import { test, fails } from "ghost:test"` (§8.9).

| Method/Property | Arity | Behavior |
|---|---|---|
| `test(name, function)` | 2 | Calls the function there and then. Under `ghost test` (§10.1) a failure is noted and the program goes on; otherwise it fails as any call does. If the function is `async`, the test waits for it. A test inside another is a `Value` error. |
| `fails(function)` | 1 | Calls the function and answers the `Error` it failed with. An assertion error if it did not fail. It waits for one that is `async`. |

### 9.14 `reflect`

Import: `import "ghost:reflect"` (§8.9). What functions and classes declare.
A type is told by two entries of a map: **`types`**, a list with a string for each kind of
value (`"number"`) and the class, trait, interface, enum or `type` itself for each of those, empty if
there is no type, and **`nullable`**, whether it takes `null`. What has parts is a map with a `kind`:
`"exact"` with a `value`, `"list"` or `"Set"` with `items`, and `"map"` with either `keys` and `values` or
`fields`, a map with the type of each key. A type in one of these is a map with `types` and `nullable`.

| Method/Property | Arity | Behavior |
|---|---|---|
| `members(class)` | 1 | A list with a map for each member of a class, trait, interface or enum, and of everything a class is built on, first the oldest. Each has `name`, `kind` (`"field"`, `"method"`, `"getter"`, `"setter"` or `"case"`), `static`, `private`, `readonly`, `abstract`, and its type, which for a method is what it gives back. A method also has `parameters`, and `async`. A getter and setter with one name are one getter. The constructor is not among them. |
| `parameters(function)` | 1 | A list with a map for each parameter of a function, or of the constructor that `new` calls for a class: `name` (`null` for a pattern), its type, `optional`, `rest`, and `default` if that is written out. |
| `result(function)` | 1 | The type of what a function gives back. |
| `type(type)` | 1 | What a `type` of the program stands for. |

Functions that are part of Ghost say nothing about themselves: they are an `Argument` error.

### 9.15 `terminal`

Import: `import { Box, style } from "ghost:terminal"` (§8.9). What makes output
nice to look at. `docs/terminal.md` is the page, `conformance/cases/terminal.cases` has the
cases.

Each function and tag answers a string, which may have several lines and, on a terminal with colour,
styles as escape sequences. A value that is not a string is drawn as `console.log()` shows
it. Escape sequences in what is given to them are read as styles; any other, and any other
control character, is left out. Options come in a map: one that a function does not have is an
`Argument` error, `null` is as good as none, a value of the wrong type is an `Argument` error
and one that is out of range or no known word a `Value` error.

| Method/Property | Arity | Behavior |
|---|---|---|
| `bars(amounts, options?)` | 1–2 | A bar for each entry of a map with numbers that are not below zero. Options: `width` of the whole chart (60, or that of the terminal if it is less), `color`. |
| `blend(colors, count)` | 2 | A list of so many colours, as `"#rrggbb"`, from the first to the last of at least two. They are mixed as eyes see them (Oklab), as in `gradient()`. |
| `borders` (property) | — | A map with the characters of each border that has a name, in the form that `border` takes. |
| `<Box>` | — | A line around its children: `style()` with `border: "rounded"` and `padding: [0, 1]` unless they are given. |
| `bullets(items, options?)` | 1–2 | A line for each item. A list inside it belongs to the item before it. Options: `numbered` (`true` or `"roman"`), `marker` (`"•"`, or a function that gets the item), `color` of the markers. A marker that has a colour keeps it, and one with several lines goes on beside the item. |
| `code(text)` | 1 | A program in Ghost, in the colours of reports. |
| `colors` (property) | — | How many colours the terminal has: 16777216, 256, 16 or 0. |
| `<Column>` | — | Its children below each other. Attributes: `gap`, `align` (`"left"`, `"center"`, `"right"`). |
| `gradient(text, colors, options?)` | 2–3 | A text whose colour goes from one to the next of at least two. Option: `angle` in degrees (0: from left to right; 90: from top to bottom), for which a line counts as twice as high as a column is wide. |
| `height` (property) | — | How many lines the terminal has, or 24. |
| `isDark` (property) | — | Whether what is behind the letters is dark. `COLORFGBG` says it, or the terminal is asked and has 300 ms to answer; `true` if nobody knows. |
| `markdown(text, options?)` | 1–2 | Headings, paragraphs, lists, tasks, quotes, tables, code, links and rules. Option: `width` (80, or that of the terminal if it is less). |
| `measure(text)` | 1 | How many columns the widest line takes up. |
| `meter(share, options?)` | 1–2 | A bar that is filled to a part from 0 to 1; anything else is a `Value` error. Options: `width` with the label (40, or that of the terminal if it is less), `color` (a list blends), `label` (the percentage, rounded down). |
| `notify(text)` | 1 | Has the desktop show a text (OSC 9). Nothing happens without a terminal. |
| `<Overlay>` | — | Its first child with the others in front. Attributes: `align` and `vertical` (`"center"`), or `column` and `row`, from 0. Of a wide letter that is half covered nothing is seen. |
| `pixels(rows)` | 1 | A picture from a list of rows, which are lists of colours or `null` for nothing. Two rows are one line. Without colours, ` ░▒▓█` say how light they are. |
| `<Row>` | — | Its children beside each other. Attributes: `gap`, `align` (`"top"`, `"center"`, `"bottom"`). |
| `sparkline(numbers)` | 1 | How numbers go up and down, in one line. `null` is a gap. |
| `strip(text)` | 1 | The text without styles. |
| `style(options)` | 1 | A function that gives a text a look, which is also a tag: `<Title>Ada</Title>`. Options for letters: `color`, `background`, `bold`, `dim`, `italic`, `underline`, `strike`, `reverse`, and `cursor` (`true`, `"block"`, `"underline"`, `"bar"`), which puts the cursor of the terminal on the first letter while an app runs; `blink` says whether that one blinks. Inside each other, the inner one has the last word. Any other option makes a block (below). |
| `table(rows, options?)` | 1–2 | Rows that are maps or lists. Options: `columns` (a list of names, which are the keys if rows are maps, or a map with a name for each key), `border` (a name) and `borderColor`, `lines` between rows, `width`, `fill` (as wide as `width` even if it needs less), `style(value, column, row)`, which answers options for letters and `align` or `null`; `row` counts from 0 and is `null` for the names. Columns with only numbers are at the right. |
| `<Text>` | — | Its children with the look that its attributes say, which are the options of `style()`. |
| `tree(value, options?)` | 1–2 | A map as branches, with maps and lists in it as branches of those. Options: `color` of the branches, or a function that gets what they are below, and `marks`, a map with `item`, `last`, `down` and `gap`. |
| `truncate(text, width)` | 2 | Each line cut to a width, with `…` at the end of one that was longer. |
| `width` (property) | — | How many columns the terminal has, or 80. |
| `wrap(text, width)` | 2 | Lines broken between words, or inside one that is longer than the width. |

In a tag of this module children stand below each other, but for those of a `<Row>` and an `<Overlay>`.
One that is a list stands on one line. An `App` is drawn as its `view()`.

The options of `style()` that make a block, from the inside out:

- `width` and `height` are of the whole block with its border, without its margin. Content is
  wrapped to the width, or to that of the terminal; what is higher than `height` is not cut.
- `align` (`"left"`, `"center"`, `"right"`) and `vertical` (`"top"`, `"center"`, `"bottom"`) say where
  the content is in that. The room that is left over is filled with `fill`, a text that begins again
  in each piece of it, in `fillColor`.
- `padding` is room inside the border and `margin` outside it: a number for the lines above and below,
  with twice as many columns at the sides, a list of both, or a map with `top`, `right`, `bottom`
  and `left`. The background goes behind the padding and the border, and not the margin. An
  underline is only under the content.
- `border` is `"rounded"`, `"square"`, `"thick"`, `"double"`, `"ascii"`, `"none"`, or a map with a character
  for `top`, `right`, `bottom`, `left`, `topLeft`, `topRight`, `bottomLeft` and `bottomRight`. A side that
  is not in it is not drawn, and a corner that is not is as the line it belongs to. `borderColor` is
  its colour, or a list of them that go around it, turned by `borderTurn` from 0 to 1; without
  one it is dim. `title` goes into the line at the top, if there is one.

A colour is one of the sixteen of the terminal (`black`, `red`, `green`, `yellow`, `blue`,
`magenta`, `cyan`, `white`, `gray`, and `brightRed` to `brightWhite`), `orange`, `pink`,
`purple`, `teal`, a mix such as `"#ff7eb6"` or `"#f7b"`, or a number from 0 to 255. A terminal with fewer colours gets
the nearest it has. There are no styles where the output is not a terminal, with `NO_COLOR`,
in a page that a server answers, and under `ghost test`.

**Questions and apps.** `docs/apps.md` is the page, `conformance/cases/apps.cases` has the
cases. Options are checked as above.

| Method/Property | Arity | Behavior |
|---|---|---|
| `App` | — | The abstract class of an app. `view()` has to be there; `start()`, `key(key)`, `paste(text)`, `mouse(event)`, `resize(width, height)`, `focused(isFocused)`, `release(key)` and `interrupt()` can be, and may be `async`. It has `quit(answer?)`, `every(milliseconds, work)`, `window(options)`, `suspend()` and `isRunning`. |
| `ask(question, options?)` | 1–2 | A promise of a text, or `null` after escape. Options: `default`, `text`, `placeholder`, `secret`, `check` (a function that gets the text and answers what is wrong or `null`; it may be `async`). |
| `choose(question, items, options?)` | 2–3 | A promise of one of a list, or of a key of a map whose values are shown; `null` after escape. Options: `many` (the answer is a list, in the order of the items), `height` (8). Nothing to choose from is a `Value` error. |
| `confirm(question, options?)` | 1–2 | A promise of a boolean, `false` after escape. Option: `default` (`true`). |
| `progress(items, title?)` | 1–2 | A generator of what is in a list or a generator, which shows how far a loop has got. |
| `run(app, options?)` | 1–2 | A promise of what the app gave to `quit()`. Options: `fullScreen`, `mouse`, `releases` (kitty's keyboard protocol), `title`, `color` and `background` of the terminal, `progress` (0 to 1, or `true`; OSC 9;4), all of which `app.window()` changes and the end undoes, and `keep` (`true`: the last picture stays). Rejected if anything in the app fails. An app that runs already is a `Value` error. |
| `simulate(app, options?)` | 1–2 | A `Simulation` of a terminal, for tests, with an app or a function without parameters in it. Options: `width` (80), `height` (24). It has `press(...keys)`, `type(text)`, `paste(text)`, `click(column, row)` and `resize(width, height)`, which are `async` and throw what fails in the app, and `text`, `answer`, `isRunning`, `width` and `height`. There is one at a time. |
| `spin(title, work)` | 2 | A spinner until a promise, or what a function answers, has settled; then the same as that. |

The parts of apps. `docs/parts.md` is the page, `conformance/cases/parts.cases` has the cases. Each
but `keyHelp` is a class that extends `App`, and can be run or be a part of another app.

| Part | Options of `new` | What else it has |
|---|---|---|
| `FilePicker(options?)` | `folder` (`"."`), `endings`, `hidden`, `height` (10) | Answers the path of a file, or `null` after escape. `file`, `folder`. A folder that can't be opened is a `System` error of `new`, and shown afterwards. |
| `keyHelp(keys, options?)` | `full` (a line for each), `width` | A function: the keys of a map and what they do. |
| `List(items, options?)` | `height` (8), `search`, `many`, `pages`, `draw(item, isHere)` | `item`, `chosen`, `labels`, `words`, `at`, `go(place)`, `toggle()`, `change(items)`. It can be empty. |
| `Motion(value?, options?)` | `time` (400), `ease` (`"inOut"`, `"linear"`, `"in"`, `"out"`, `"spring"`) | `value`, `goal`, `isMoving`, `to(number)`, `jump(number)`. Where it is follows from the time alone; on a new way it starts from where it is, and a spring also as fast as it was. |
| `Pages(items, options?)` | `size` (10), `numbers` | `items` of the open page, `count`, `at`, `go(page)`, `change(items)`. |
| `Spinner(options?)` | `kind` (`"dots"`), `title`, `color`, `frames`, `time` | |
| `Stopwatch()` | | `time`, `isGoing`, `start()`, `stop()`, `reset()`. |
| `Table(rows, options?)` | Those of `table()`, `height` (8) | `item`, `at`, `go(place)`, `change(rows)`. |
| `Tabs(names, options?)` | `width`, `color` | `name`, `at`, `view(page?)`, which hangs a page below them. |
| `TextArea(options?)` | `text`, `placeholder`, `width` (60), `height` (6), `grow` (the height it may get to), `numbers`, `isFocused` | `text`, `row`, `column`, `isFocused`, `change(text)`, `write(text)`. |
| `TextField(options?)` | `text`, `placeholder`, `secret`, `width`, `limit`, `suggestions`, `isFocused` | `text`, `cursor`, `change(text)`, `write(text)`. Tab, right or end take the suggestion that is shown. |
| `Timer(milliseconds)` | | `left`, `isOver`, `isGoing`, `start()`, `stop()`, `reset()`. Answers whether it got to the end. |
| `Viewport(text?, options?)` | `width`, `height` (12), `bar` (`true`), `numbers` | `top`, `last`, `share`, `go(line)`, `change(text)`, `resize(width, height)`. |

- A part that moves asks for the next picture while `view()` is called, so an app that shows it is
  drawn again without `every()`, and one that does not costs nothing.
- An app is drawn after everything that happened to it and after anything else in the program
  has gone on, at most once in 16 ms for the latter. `view()` can be called at any time and should
  change nothing.
- A key is called what it writes, or `enter`, `tab`, `escape`, `backspace`, `delete`, `insert`, `up`,
  `down`, `left`, `right`, `home`, `end`, `pageUp`, `pageDown`, `f1` to `f12`, with `ctrl+`, `alt+` and
  `shift+` before it, in that order. What was typed before an app began is for the next one.
- Of apps that run at the same time, the one that began last has the screen and the keys.
- Ctrl-C calls `interrupt()`, which ends the program with status 130 unless the app has its own.
- What the program prints meanwhile goes above the app, or comes after it with `fullScreen`.
- The terminal is as it was before a report is printed, and whenever the program ends.
- Keys come from the terminal of the output if the input is something else.
- Without a terminal, `run()` is a `System` error, a question writes itself and reads a line,
  `progress()` shows nothing and `spin()` only its title. At the end of the input `ask()` answers its
  `default` or `null`, `choose()` `null` and `confirm()` `false`.

**Commands.** `Command` says what a program can be told to do where it is started. `docs/commands.md` is the page,
`conformance/cases/commands.cases` has the cases, and `ghost` itself reads its own command line in the same way.

| Static method | Arity | Behavior |
|---|---|---|
| `Command.add(signature, about, work)` | 3 | Adds a command. A signature that can't be read, and one with the name of another, is a `Value` error. |
| `Command.run([options])` | 0–1 | Finds the command, calls `work` with a map of all that it takes, waits for it, and answers what it does. Options: `name`, `about`, `version`, `arguments`. |
| `Command.fail(message)` | 1 | Writes the message to standard error and ends the program with status 1. |

- **A signature** is one or more words, or none for what the program does by itself, and then in braces what it takes:
  `{name}`, `{name?}`, `{name=default}`, `{...names}`, `{...names?}`, `{--flag}`, `{--name=}`, `{--name=default}`,
  `{--name=*}`, and `{--n|name=}` with a short form. After `: ` comes what it is about. `{--dry-run}` is `dryRun` in
  the map.
- **A default that is a number** takes only numbers. All else is a string, a flag a boolean, and `*` and `...` a list.
- **Options** may stand anywhere after the name of a command, as `--name value`, `--name=value`, `-n value`, `-nvalue`
  and, for flags, `-abc`. After `--` nothing is one. A negative number is no option.
- **`-h` and `--help`**, `help` before a command, and a program with commands that is given nothing show a page of
  help and end the program with status 0, as `-v` and `--version` do if it has a version. A program can use these
  names itself.
- **A mistake** goes to standard error, with what may have been meant, and ends the program with status 2. Nothing of
  this can be caught.

---

## 10. CLI and Embedding

### 10.1 CLI

```
ghost [options] [file] [arguments...]
ghost check [--json] [paths...]
ghost fmt [--check] [paths...]
ghost test [--only words] [--json] [paths...]
ghost convert <paths...>
```

`ghost --help` lists these, `ghost fmt --help` tells of one, and each option has a long form as well:
`--help`, `--version`, `--time` and `--interactive`. Without a path a command takes the current folder, all but
`convert`, which rewrites programs into another language. Nothing after the file of a program is for Ghost. A file or
folder that is there wins over a command of the same name. A mistake on the command line has status 2.

| Option | What it does |
|---|---|
| *(nothing)* | Starts the prompt (§10.2). |
| `file` | Runs the file. The status is 1 if it failed. |
| `-h`, `--help` | Shows the page of help. |
| `-v`, `--version` | Shows the version. |
| `-t`, `--time` | Says how long the program took. |
| `-i`, `--interactive` | Runs the file, and then starts the prompt with all it has declared, also if it failed. |

`ghost check` reads programs, and the files they import, and reports what is certain to
fail once a program gets there, without running anything: names that nothing declares,
imports of what is not there, calls with too few arguments, classes that can't be made,
and members that do not exist or may not be used from there. The words are those of the
report that running would give. It knows a value if its name can only stand for one
thing: a function, class, enum or import that nothing assigns to, or a variable that is
never changed and holds an instance or something written out. Of anything else it says
nothing. A file is looked for next to the one that imports it, then in the folders
around that, up to the current one. It also reports what is imported and never used, and
what is declared in a block and never used, as `unused`. The status is 1 if there is anything to report.
`--json` answers `{"problems": […]}` on standard output: each has a `kind` and a
`message`, and a `file`, `line`, `column` and `length` (from one, in characters), `help`
and a `related` place where there is one. `-` alone stands for standard input. For programs in
Rust, `Checker` does the same for a host, and `Checker::for_editing` answers an editor that asks
what could be written at a place or what a name means. `docs/checking.md` is the page for the
documentation site.

What each module and each kind of value has is in `docs/reference`, one page for each, with the
names and types of what a function takes. `docs/tour.md` is the language on one page. An editor
shows both, and `crates/ghost-lang/tests/reference.rs` compares them with the library and runs their
examples.

`ghost fmt` writes programs in one style, in place: four spaces for a level, double
quotes, a `;` after every statement, one space where one belongs. Where a line ends is
up to whoever wrote it, except that a statement begins a new one unless its block is on
one line. There is an empty line around a function, class or method over several lines,
before a `return` that is not the first in its block, and after the imports. A file ends with
one new line, however many it had. Imports that
follow each other are sorted by the length of their line, and the names in each likewise:
first those of modules, then files, which only move if none of them does more than declare
something. It only writes what says the same, token for token and comment for comment.
With `--check` it changes nothing, names the files it would change and ends with 1 if
there are any. `-` alone stands for standard input, and the answer goes to standard
output. A folder stands for every `.gs` file in it. What cannot be read as a program is
reported and left alone, and the status is 1. `docs/formatting.md` is the page for the
documentation site.

`ghost test` runs programs whose names end in `.test.gs`: those in a folder and the
folders in it, the current one if none is given, or the files that are named, whatever
they are called. Each runs by itself, one after the other, and `ghost:test` (§9.13) makes
the tests in it. What fails in a test is reported and the program goes on; what fails
outside of one ends that program and counts as a failure, as does `os.exit()`. `--only`
runs the tests with some words in their name, in capitals or not. An import is looked for
next to the file, then in the folders around it, up to the one that Ghost was started in.
What a test prints is shown under its name, also in a terminal how long it took if that
was more than a tenth of a second. The status is 1 if a test failed or none ran. `--json`
answers `{"files": […]}`. For programs in Rust, `Interpreter::test` does the same for a host.
`docs/testing.md` is the page for the documentation site.

`ghost convert` rewrites programs from before 1.0 in place: it adds `let`, `;` and the
braces of an import, and takes the `function` from in front of a method. A folder
stands for every `.gs` file in it. What cannot be read as a program is reported and
left alone.

### 10.2 The prompt

`ghost` alone reads one statement at a time, shows what it is worth and keeps what it declares. A statement can take
several lines, and is coloured while it is typed. What was typed before is there again next time. Ctrl-C drops the
line, Ctrl-D ends the prompt, and a failure is reported without ending it.

### 10.3 Embedding

A program written in Rust runs Ghost with the crate `ghost-lang`: `Interpreter` runs programs and calls their
functions, `Module` and `HostClass` add functions and classes under a scheme of the host's own (§8.9), and a
failure comes back as data. A host with frames gives waiting functions their turn with `turn()` and the collector
its time with `collect_for()`, can change a program while it runs with `reload()`, and can stop one from another thread.
`docs/embedding.md` is the page, whose examples run as tests.

An interpreter is on its own: two of them share nothing, and each stays on the thread it was made on.

There is no way to load native code from a program. What Ghost can do is up to the host it runs in.
