# Checking

`ghost check` finds mistakes in programs without running them.

```
ghost check main.gs src
```

It reads the files it is given, every `.gs` file in a folder, and whatever those import.
Nothing in them runs: no file is written, no window opens.

```ghost
import "ghost:math";

class Player {
    score = 0;

    constructor(name) { this.name = name; }
}

function report(player) {
    console.log(`${player.name}: ${math.flor(player.score)}`);
}

const ada = new Player();
ada.scroe = 10;
```

```
property error: module `math` has no method `flor`
  --> main.gs:10:41
   |
10 |     console.log(`${player.name}: ${math.flor(player.score)}`);
   |                                         ^^^^
   |
   = help: did you mean `math.floor()`?
argument error: `Player()` expects at least 1 argument, got 0
  --> main.gs:13:13
   |
13 | const ada = new Player();
   |             ^^^
property error: class `Player` has no property `scroe`
  --> main.gs:14:5
   |
14 | ada.scroe = 10;
   |     ^^^^^
   |
   = help: did you mean `score`?
```

## What it finds

- Anything that can't be read as a program, everywhere in the file.
- Names that nothing declares, also in functions that are never called.
- Assignments to a `const`, and names declared twice.
- Imports of files and modules that are not there, or don't have what is asked of them.
- Calls with too few arguments, and calls of things that can't be called.
- Classes that leave something out that they promised, or can't be made with `new`.
- Members that a class, an enum or a module does not have, that are private, or that can
  only be read.
- Values that don't fit a [type](types.md), and what a type says a value can't do.
- What is imported or declared and never used.

## What is never used

```ghost
import { max, min } from "ghost:math";

function strongest(enemies) {
    const count = enemies.length();

    return max(enemies.map(enemy => enemy.health));
}
```

```
unused: `min` is imported, but never used
 --> main.gs:1:15
  |
1 | import { max, min } from "ghost:math";
  |               ^^^
unused: `count` is declared, but never used
 --> main.gs:4:11
  |
4 |     const count = enemies.length();
  |           ^^^^^
```

These don't make a program fail, but they are in the way of whoever reads it, and often what is
left of a mistake. A variable that is only given values counts as well.

- `strongest` itself is not reported. What a file declares outside of any function is there for whoever
  wants it, such as a program in Rust that calls it by its name.
- `import "./level";` can be there for what the file does, so that is never reported either.
- Neither are parameters, the variable of a loop, the names in `const [first, second] = names;`, where one has to
  stand before the other, and any name that begins with `_`.

## What it does not find

But for what is never used, it only reports what is certain to fail if the program gets there. It knows a value when
there is one thing the name can stand for: a function, a class, an import, or a variable
that holds an instance or something written out and is never assigned to again. What comes
in as an argument could be anything, so `player.scroe` in `report` above would go by
without a word. With a type it would not: write `report(player: Player)`.

It also knows what the functions and classes of the library give back, so a wrong name on an
answer from `fetch()` is found:

```ghost
import { fetch } from "ghost:http";

const answer = await fetch("https://example.com");
if (answer.isOK()) { console.log(answer.text()); }
```

```
property error: class `Response` has no method `isOK`
 --> main.gs:4:12
  |
4 | if (answer.isOK()) { console.log(answer.text()); }
  |            ^^^^
  |
  = help: did you mean `isOk`?
```

## Editors, agents and build servers

It ends with 1 if there is anything to report. `--json` answers in a form for other
programs, with one object on one line:

```
ghost check --json src
```

```json
{"problems":[{"kind":"name error","message":"there is no variable called `totl`","file":"main.gs","line":2,"column":27,"length":4,"help":"did you mean `total`?","related":{"file":"main.gs","line":1,"column":5,"length":5}}]}
```

Lines and columns count from one, in characters. `help` is there if something can be
suggested, and `related` if another place matters, such as where the name was declared.
`problems` is empty when all is well.

`-` alone stands for standard input, for an editor to check what is not saved yet.
