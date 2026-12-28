# A tour of Ghost

The whole language on one page: enough to read any program, and to write your own.

```ghost
let names = ["Ada", "Grace", "Linus"];

for (let name in names) {
    console.log(`Hello, ${name}!`);
}
// Hello, Ada!
// Hello, Grace!
// Hello, Linus!
```

A statement ends with `;`, and `//` begins a comment. `console.log()` writes something down, which is the quickest way
to see what a program does.

## Variables

`let` makes a variable, and `=` changes one that is there. `const` makes one that never changes:

```ghost
const GRAVITY = 900;
let score = 0;

score = 10;
score += 5;
score++;
console.log(score); // 16
```

A name has to be made before it is used, so a slip such as `scoer = 10;` is found at once. A variable lives in the
block that it is made in, between `{` and `}`, and in all blocks inside of that.

A type can say what a variable holds, and `type` gives one a name. See [Types](types.md):

```ghost
type Level = "easy" | "hard";

let level: Level = "easy";
let names: list<string> = [];
```

## Values

| | |
| --- | --- |
| `12`, `0.5`, `1_000_000`, `0xff`, `0b1101` | numbers |
| `"text"`, `'text'`, `"\u{e9}"` | strings, the last with a character by its number |
| `` `with ${values}` `` | a string with values in it |
| `true`, `false` | booleans |
| `null` | nothing |
| `[1, 2, 3]` | a list |
| `{ x: 10, y: 20 }` | a map |

`+` joins two strings, but never a string and a number, as that is mostly a mistake. Write a text between backticks for
that:

```ghost
let coins = 12;
console.log(`You have ${coins} coins, and ${100 - coins} to go.`); // You have 12 coins, and 88 to go.
```

## Lists and maps

A list has values in order, counted from 0. A map has them by name:

```ghost
let bag = ["rope", "lamp"];
bag.push("key");
console.log(bag[0], bag.length()); // rope 3

let hero = { name: "Ada", health: 3 };
hero.health -= 1;
console.log(hero.name, hero["health"]); // Ada 2
```

What isn't there is `null`: `bag[99]` as well as `hero.armor`. The pages about `list` and `map` have all that they can
do.

Values can be taken out of both by their place or name:

```ghost
let [first, second] = ["rope", "lamp"];
let { name, health } = { name: "Ada", health: 3 };
console.log(second, name); // lamp Ada
```

A `Set` has everything in it once, and knows at once whether something is in it:

```ghost
let visited = new Set(["hall"]);
visited.add("attic");
console.log(visited.contains("hall"), visited.length()); // true 2
```

## Deciding

```ghost
let health = 1;

if (health <= 0) {
    console.log("Game over");
} else if (health == 1) {
    console.log("Careful!");
} else {
    console.log("All good");
}
// Careful!
```

One statement on the same line needs no braces: `if (health <= 0) return;`.

Only `false` and `null` count as false. A `0` and an empty string don't.

`and`, `or` and `!` combine conditions and answer `true` or `false`. For a value to fall back on there is `??`, and `? :`
picks one of two:

```ghost
let saved = null;
let name = saved ?? "Nobody";
let lives = 1;
console.log(name, lives == 1 ? "life" : "lives"); // Nobody life
```

`switch` compares one value with several:

```ghost
let direction = "left";

switch (direction) {
    case "left", "right" { console.log("along"); }
    case "up" { console.log("up"); }
    default { console.log("nowhere"); }
}
// along
```

## Repeating

`for` goes through a list, a map, a set, a string or a range. `1..3` has its end in it, and `0..<3` doesn't:

```ghost
for (let step in 1..3) { console.log(step); }
// 1
// 2
// 3

for (let index, name in ["rope", "lamp"]) { console.log(index, name); }
// 0 rope
// 1 lamp
```

`while` goes on as long as something is so. `break` ends a loop, and `continue` begins its next round:

```ghost
let number = 100;
while (true) {
    number = number / 2;
    if (number < 10) { break; }
}
console.log(number); // 6.25
```

## Functions

```ghost
function damage(power, armor = 0) {
    return power - armor;
}

console.log(damage(10), damage(10, 3)); // 10 7
```

A function is a value too, so it can be handed to another. The short way to write one is `=>`:

```ghost
let scores = [3, 9, 5];
console.log(scores.map(score => score * 10));   // [30, 90, 50]
console.log(scores.filter(score => score > 4)); // [9, 5]
```

It can use what is around it, and keeps it:

```ghost
function counter() {
    let count = 0;

    return () => { count++; return count; };
}

let next = counter();
next();
console.log(next()); // 2
```

What nests deeply can be written as tags. Each calls the function it names, with its attributes and what is
between its ends:

```ghost
import { Box, Row } from "ghost:terminal";

function Lives({ count }) {
    return (
        <Row gap={1}>
            {count} lives
        </Row>
    );
}

console.log(<Box title="Ada"><Lives count={3} /></Box>);
// ╭─ Ada ───╮
// │ 3 lives │
// ╰─────────╯
```

With a small letter a tag is an element of a web page, and whatever is put into one is escaped:

```ghost
const name = "<Ada>";

console.log(<p class="greeting">Hello {name}</p>); // <p class="greeting">Hello &lt;Ada&gt;</p>
```

The page about [tags](tags.md) has the rest, [Pages of HTML](html.md) has the elements, and [On the web](web.md) shows
how a server answers with them.

## Classes

```ghost
class Enemy {
    health = 3;

    constructor(name) {
        this.name = name;
    }

    hit() {
        this.health--;

        return this.health <= 0;
    }
}

let slime = new Enemy("Slime");
slime.hit();
console.log(slime.name, slime.health); // Slime 2
```

The page about classes has the rest: `extends`, traits, `private`, `static` and more.

## More than one file

`import` brings in what another file has, or a module that comes with Ghost:

```ghost
import "ghost:math";
import { integer as dice } from "ghost:random";

console.log(math.round(2.6)); // 3
console.log(dice(1, 6) <= 6); // true
```

What another file may use is marked with `export`:

```ghost
export class Player {
    health = 3;
}
```

A file beside this one then says `import { Player } from "./player";`.

A module's name is taken by the import, so a variable called `math` would hide the module. That is the same with
classes, and why a game's fonts are better called `title` or `small` than `font`.

## When something fails

A program that does something impossible stops, and says what, where, and often how to fix it. `try` and `catch` let it
go on:

```ghost
import "ghost:json";

try {
    json.decode("{ broken");
} catch (error) {
    console.log("That was no JSON.");
}
// That was no JSON.
```

## Waiting

An `async` function can wait while the rest of the program goes on. A call of it answers a promise.

```ghost
import "ghost:timer";

async function cook(dish) {
    await timer.wait(20);

    return `hot ${dish}`;
}

console.log(await cook("soup"));                             // hot soup
console.log(await Promise.all([cook("tea"), cook("rice")])); // ["hot tea", "hot rice"]

const blinking = timer.every(500, () => console.log("blink"));
blinking.stop(); // every promise has this
```

A function with a `yield` gives its values one at a time, as they are asked for:

```ghost
function countdown(count) {
    while (count > 0) {
        yield count;
        count -= 1;
    }
}

console.log([...countdown(3)]); // [3, 2, 1]
```

## A program from before 1.0

It has neither `let` nor `;`. `ghost convert` followed by its folder adds them, and
[Coming from before 1.0](upgrading.md) has the rest.
