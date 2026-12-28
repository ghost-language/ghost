# Formatting

`ghost fmt` writes programs in one style, so that nobody has to think about it.

```
ghost fmt main.gs src
```

It rewrites the files it is given, and every `.gs` file in a folder. A file that can't
be read as a program is reported and left alone. What a program does never changes: the
formatter checks its own work before it writes anything.

## What it does

```
let total=0;for(let i=0;i<3;i++){total+=i}
let ada={name:'Ada',langs:[ 'ghost','rust' ]};
```

becomes

```ghost
let total = 0;
for (let i = 0; i < 3; i++) { total += i; }
let ada = { name: "Ada", langs: ["ghost", "rust"] };
```

- A level is four spaces.
- Strings have double quotes, unless there is one inside.
- Every statement ends with `;`. The answer of a block on one line does not need one:
  `if (ready) { "go" } else { "wait" }`.
- A body without braces stays without them: `if (ready) return;`.
- A list, a map or a call whose closing bracket has a line of its own has a `,` before it.
- Imports go by the length of their line, and so do the names in them.
- What takes several lines has room around it, and so does `return`.
- There is at most one empty line in a row, and none where a block begins or ends.
- A file ends with one new line: more are taken out, and one that is missing is added.
- Comments at the ends of lines that follow each other stand below one another.

## Imports

The shortest goes first. What comes with Ghost is above the files of the program:

```
import { Response, abort, redirect } from "ghost:http";
import { Enemy, Hero } from "./characters";
import "ghost:math";
import { Level } from "./level";
```

becomes

```ghost
import "ghost:math";
import { abort, Response, redirect } from "ghost:http";
import { Level } from "./level";
import { Hero, Enemy } from "./characters";
```

- An empty line begins a new group, and each is sorted by itself.
- A comment above an import goes where that goes. One that the file begins with stays there.
- **Importing a file runs it,** so its place can matter. Files are only sorted if none of those in a group does more
  than declare things: functions, classes, enums, and variables with a value that is written out. One that prints
  something, or that calls a function to get a value, keeps the whole group in the order you gave it.
- Nothing is sorted if the order says which of two equal names counts, nor next to an `import *`.

With `-` nobody knows where the files are, so those stay as they are.

## Room

```
function reward(player, coins) {
    const total = player.coins + coins;
    player.coins = total;
    return total;
}
class Chest {
    coins = 10;
    open(player) {
        return reward(player, this.coins);
    }
}
```

becomes

```ghost
function reward(player, coins) {
    const total = player.coins + coins;
    player.coins = total;

    return total;
}

class Chest {
    coins = 10;

    open(player) {
        return reward(player, this.coins);
    }
}
```

There is an empty line

- before and after a function, a class or a method that takes up several lines,
- before a `return` that is not the first thing in its block,
- after the last import.

If there are comments above, it goes before those. Functions and methods on one line can stand close together:

```ghost
class Vector {
    constructor(public x, public y) {}

    get isZero() { return this.x == 0 and this.y == 0; }
    plus(other) { return new Vector(this.x + other.x, this.y + other.y); }
}
```

## Where lines end

That is up to you. The formatter never joins two lines or takes a long one apart, because
where a line ends often says something. It only begins a new line for a new statement, and
indents what goes on over several. Empty lines of your own stay as well:

```ghost
let scores = [12, 40, 31];

let best = scores
    .filter(score => score > 20)
    .map(score => score * 2);

console.log(best); // [80, 62]
```

## Checking, and editors

`--check` changes nothing. It names the files that are not formatted and ends with 1 if
there are any, which is what a build server needs:

```
ghost fmt --check src
```

With `-` it reads a program from standard input and writes it to standard output, which
is what an editor needs:

```
ghost fmt -
```

There are no settings.
