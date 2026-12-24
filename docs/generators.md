# Generators

A function with a `yield` in it gives its values one at a time. A loop takes them:

```ghost
function countdown(count) {
    while (count > 0) {
        yield count;
        count -= 1;
    }
    yield "lift-off";
}

for (let step in countdown(3)) {
    console.log(step);
}
// 3
// 2
// 1
// lift-off
```

Such a function is called a generator. It runs until its next `yield`, and stays there
until it is asked for more. So it can go on for ever, and only what is needed is worked out:

```ghost
function squares() {
    let number = 1;
    while (true) {
        yield number * number;
        number += 1;
    }
}

for (let square in squares()) {
    if (square > 20) { break; }
    console.log(square);
}
// 1
// 4
// 9
// 16
```

`...` takes everything it gives, for a list or a call:

```ghost
function dice(sides) {
    for (let side in 1..sides) { yield side; }
}

console.log([0, ...dice(4)]); // [0, 1, 2, 3, 4]
```

## Values that lie deep

It is a good way to go through something with many levels, because whoever uses it needs
to know nothing about them:

```ghost
function files(folder) {
    for (let entry in folder.entries) {
        if (entry.entries == null) {
            yield entry.name;
        } else {
            for (let name in files(entry)) { yield `${entry.name}/${name}`; }
        }
    }
}

const music = { name: "music", entries: [{ name: "intro.ogg" }] };
const game = { name: "game", entries: [{ name: "map.json" }, music] };

for (let name in files(game)) { console.log(name); }
// map.json
// music/intro.ogg
```

## One step at a time

`next()` asks for one value. After the last it answers `null`, and `isDone` is `true`.

```ghost
function door() {
    yield "closed";
    yield "opening";
    yield "open";
}

const state = door();

console.log(state.next(), state.next()); // closed opening
console.log(state.next(), state.next()); // open null
console.log(state.isDone);               // true
```

In a game this makes a story that goes on a little each frame.

## Rules

- `yield value;` is a statement. `yield;` gives `null`.
- `return;` ends the generator. It can't return anything, because its values are what it
  yields.
- Methods and short functions can be generators. Constructors, getters, setters and `async`
  functions can't.
- A written type is that of each value: `function names(): string { yield "Ada"; }`.
