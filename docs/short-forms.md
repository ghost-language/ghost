# Short forms

A few ways to say common things with less.

## Short functions

A function that only works out a value can be written with `=>`. What comes after it is
what the function returns.

```ghost
let scores = [12, 40, 31];

console.log(scores.map(score => score * 2));     // [24, 80, 62]
console.log(scores.filter(score => score > 20)); // [40, 31]
console.log(scores.sort((a, b) => b - a));       // [40, 31, 12]
```

One parameter needs no brackets. None, several, or one with a default do:

```ghost
let hello = () => "Hello!";
let area = (width, height = width) => width * height;

console.log(hello(), area(3), area(3, 4)); // Hello! 9 12
```

It can also change something, which is what many callbacks are for:

```ghost
let total = 0;

[1, 2, 3].each(n => total += n);

console.log(total); // 6
```

For more than one statement, use a block. As in any function, `return` says what it
answers.

```ghost
let grade = score => {
    if (score >= 40) { return "gold"; }

    return "silver";
};

console.log(grade(40), grade(12)); // gold silver
```

Since `{` begins a block, a map to return goes in brackets:

```ghost
let point = (x, y) => ({ x, y });

console.log(point(1, 2)); // {x: 1, y: 2}
```

In a method, `this` means the same in a short function as around it.

## One statement without braces

After an `if`, an `else`, a `while` or a `for`, a single statement on the same line needs no `{` and `}`:

```ghost
for (let number in 1..10) {
    if (number == 2) continue;
    if (number > 4) break;

    console.log(number);
}
// 1
// 3
// 4
```

On a line of its own it needs them, so that nobody takes the line after it for a part of it. So does whatever makes a
name, such as `let`, and an `if` whose value is used: `let word = if (done) { "yes" } else { "no" };`.

## When something may be null

`?.` goes on only if there is something to go on with. If not, the whole chain is `null`.

```ghost
let player = { name: "Ada", weapon: null };
let nobody = null;

console.log(player.weapon?.damage); // null
console.log(nobody?.name.length()); // null
```

It works for methods, for `[ ]` and for calling a function that may not be there:

```ghost
let scores = null;
let onFinish = null;

console.log(scores?.first(), scores?.[0]); // null null
onFinish?.("done");                        // does nothing
```

Only what stands right before the `?.` may be `null`. A property that does not exist is
still a mistake, and is reported.

`??` gives something else to use instead of `null`:

```ghost
let settings = { volume: 0, name: null };

console.log(settings.volume ?? 5);          // 0
console.log(settings.name ?? "Player one"); // Player one
```

The two go well together: `player.weapon?.damage ?? 1`.

## What counts as true

Only `false` and `null` count as false. Everything else counts as true, `0`, `""` and
`[]` as well, so a condition can ask whether something is there:

```ghost
let player = { name: "Ada", score: 0, weapon: null };

if (player.score) { console.log("has a score"); }     // has a score
if (!player.weapon) { console.log("has no weapon"); } // has no weapon
```

`and` and `or` take any value and answer `true` or `false`. The right side is left alone
if the left one settles it:

```ghost
let player = { name: "Ada", weapon: null };

console.log(player.weapon and player.weapon.damage > 5); // false
console.log(player.weapon or player.name);               // true
```

They never answer one of their sides. `player.name or "nobody"` is a mistake that Ghost
reports, and `player.name ?? "nobody"` is what to write.

## Putting maps together

`...` puts all that a map has into another. If both have a key, the later one counts.

```ghost
let defaults = { volume: 5, music: true };
let chosen = { volume: 8 };

console.log({ ...defaults, ...chosen, name: "Ada" }); // {volume: 8, music: true, name: "Ada"}
```

A key in `[ ]` is worked out. Without them it is the word itself:

```ghost
let kills = { orc: 2 };

function hit(kind) {
    kills = { ...kills, [kind]: (kills.get(kind) ?? 0) + 1 };
}

hit("orc");
hit("wolf");

console.log(kills); // {orc: 3, wolf: 1}
```

## Taking values apart

`{ }` on the left takes what it names out of a map or an instance, and `[ ]` the first
elements of a list.

```ghost
let player = { name: "Ada", score: 40 };

let { name, score } = player;
let [first, second] = [3, 5, 8];

console.log(name, score, first, second); // Ada 40 3 5
```

`key: other` gives it another name, and `= value` says what to use instead of `null`:

```ghost
let settings = { volume: 8 };

let { volume: loudness, theme = "dark" } = settings;

console.log(loudness, theme); // 8 dark
```

`...` and a name at the end take what is left over, as a list or a map of its own:

```ghost
let [first, ...others] = [3, 5, 8];
let { name, ...rest } = { name: "Ada", score: 40, lives: 3 };

console.log(first, others); // 3 [5, 8]
console.log(name, rest);    // Ada {score: 40, lives: 3}
```

A parameter can do the same. Whoever calls the function then says what each value is
for, in any order, and leaves out what has a default:

```ghost
function button({ text, width = 80, color = "blue" }) {
    return `${text}: ${width} wide, ${color}`;
}

console.log(button({ text: "Play" }));             // Play: 80 wide, blue
console.log(button({ width: 120, text: "Quit" })); // Quit: 120 wide, blue
```

It works in short functions and in loops too:

```ghost
let players = [{ name: "Ada", score: 40 }, { name: "Bo", score: 12 }];

console.log(players.map(({ name }) => name)); // ["Ada", "Bo"]

for (let { name, score } in players) {
    console.log(name, score);
}
// Ada 40
// Bo 12
```

## Numbers that are easier to read

A `_` between digits is there for the eye alone. `0x` begins a number in hexadecimal and `0b` one
in binary:

```ghost
console.log(1_000_000);    // 1000000
console.log(0xff, 0b1101); // 255 13
```

## Counting without the end

`0..3` counts from 0 up to and including 3. `0..<3` stops before it, which is what the
places in a list need.

```ghost
let names = ["Ada", "Bo"];

for (let i in 0..<names.length()) {
    console.log(i, names[i]);
}
// 0 Ada
// 1 Bo
```
