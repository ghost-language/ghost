# Coming from before 1.0

Ghost 1.0 is a new implementation, and on the way there the language got better in ways that older programs notice.
Most of the work is done for you:

```
ghost convert game/     # adds `let`, `;` and the braces of imports, in every file of a folder
ghost check game/       # says what else can't work, without running it
ghost fmt game/         # writes it all in one style
```

`convert` changes the files where they are, so commit them first. What follows is what it can't decide for you.

## Variables

| Before | Now |
|---|---|
| `score = 1` made a variable or changed one | `let score = 1;` makes it, `score = 2;` changes it |
| The end of a line ended a statement | `;` does |
| `x = y = 5` | Two statements |
| An empty string counted as false | Only `false` and `null` do. Write `name != ""` |

`ghost convert` can't tell where a program relied on an empty string. Look for an `if` or a `? :` around a text.

## Classes

An instance has the fields its class declares, or that its constructor sets with `this.name = …`, and no others. A field that some other
method makes has to be declared:

```ghost
class Player {
    target = null; // was made by `aim()` before

    aim(at) { this.target = at; }
}
```

- Declaring a member twice is an error. The second used to replace the first.
- `super(name)` calls the constructor of the parent. `super.constructor(name)` still does too.

## Files

- Only what a file marks with `export` can be imported from it.
- `import name from "path"` is `import { name } from "path"`, or `import "path" as name` for all of it.
- `file.write()` creates a file that isn't there. It used to refuse.

## The library

| Before | Now |
|---|---|
| `os.sleep()` in a game or server | `await wait(100)` from `ghost:timer`, which lets the rest go on |
| `math.randomInt()`, `math.randomSeed()` | `random.integer()`, `random.seed()` |
| `http.handle(path, callback)`, `http.listen(port, ready)` | `Route.get(path, answer)`, `listen(port)`: see [Web servers](web.md) |
| `ghost.extend(path)` | Gone. A host adds modules: see [Embedding Ghost](embedding.md) |
| `console.warn()` and `console.error()` wrote to standard output | They write to standard error |
| `os.args()` began with Ghost's own options | It begins with the program |

A seed gives other numbers than it did, once: from 1.0 on they stay the same.

## What was wrong and isn't any more

These gave an answer, only not the right one. A program that worked around them may have to stop doing so:

- `a and b ? x : y` asks about `a and b`. It used to be `a and (b ? x : y)`.
- `%` is on one level with `*` and `/`.
- A whole number that gets too large is an error, where it used to turn negative.
- `[1, 2][1.9]` is an error, where it used to be the item at 1.
- `m[2]` and `m[4 / 2]` are the same entry of a map.
- `reduce()` without a first value begins at the item with the place 1, as it should.
- Removing something from a list while a loop goes through it no longer makes the loop repeat an item.
- `break` outside of a loop is an error. It used to end the function, or do nothing.
- Texts in a list are shown in quotes: `["1", 1]`.
- `json.encode()` keeps the order of a map, writes an empty list as `[]` and a date as its text.
- `NaN` among numbers makes `math.min()` and `math.max()` `NaN`, wherever it is.
- A mistake in the options of `ghost` ends with status 2.

[RUST.md](../RUST.md#4-bug-ledger-do-not-carry-over) has all of them, each with a number.
