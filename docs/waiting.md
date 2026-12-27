# Waiting

Some things take time: a file from the network, a door that opens, a player who has to
answer. An `async` function can wait for them while the rest of the program goes on.

```ghost
import { wait } from "ghost:timer";

async function cook(dish) {
    console.log(`cooking ${dish}`);
    await wait(20);

    return `hot ${dish}`;
}

console.log(await cook("soup"));
// cooking soup
// hot soup
```

`wait` takes milliseconds. `await` goes on once they are over.

## Promises

A call of an `async` function runs until the function has to wait. Then it answers a
promise, which stands for what the function will return, and whoever called it goes on.
`await` waits for a promise and gives what came of it.

```ghost
import { wait } from "ghost:timer";

async function cook(dish) {
    await wait(20);

    return `hot ${dish}`;
}

const soup = cook("soup");

console.log("setting the table", soup); // setting the table Promise (waiting)
console.log(await soup);                // hot soup
```

`await` can be used in an `async` function and at the top of a file. Everything that is a
function can be `async`: a method, a static one, and a short function.

```ghost
import { wait } from "ghost:timer";

class Shop {
    static async open() {
        await wait(5);

        return new Shop();
    }

    async price(item) {
        await wait(5);

        return item.length();
    }
}

const shop = await Shop.open();
const twice = async item => await shop.price(item) * 2;

console.log(await twice("tea")); // 6
```

A constructor can't wait. Write a `static async` method that waits first, as `open` does.

Forgetting the `await` is easy, so Ghost says so:

```ghost
async function price() { return 3; }

try {
    price() + 1;
} catch (error) {
    console.log(error.message); // can't add a promise and a number
}
```

## Several things at once

Each `await` waits for one thing before the next begins. To do things side by side, start
them all, and then wait for all of them:

```ghost
import { wait } from "ghost:timer";

async function load(name, time) {
    await wait(time);
    console.log("loaded", name);

    return name.toUpperCase();
}

console.log(await Promise.all([load("map", 20), load("music", 5)]));
// loaded music
// loaded map
// ["MAP", "MUSIC"]
```

The answers are in the order of what was asked for, whichever is done first. A map works as
well: `await Promise.all({ map: load("map"), music: load("music") })` answers a map with the
same keys.

`Promise.race()` answers what is done first:

```ghost
import { wait } from "ghost:timer";

async function answer() { await wait(5); return "yes"; }
async function timeout() { await wait(500); return "too late"; }

console.log(await Promise.race([answer(), timeout()])); // yes
```

Only one piece of a program runs at any time, and others get their turn only where it says
`await`. Between two of those nothing can change behind your back.

`os.sleep()` is something else: it stops the whole program, and everything that waits.

## Timers

`ghost:timer` also calls functions, once with `after` or again and again with `every`:

```ghost
import "ghost:timer";

let left = 3;
const counting = timer.every(10, () => {
    console.log(left);
    left -= 1;
    if (left == 0) { counting.stop(); }
});

await counting;
console.log("go");
// 3
// 2
// 1
// go
```

If the function is `async`, the next call waits for this one to end, so there is never more than
one at a time.

`timer.now()` is how long the program has been running, for measuring how long something takes.

## Stopping

Every promise has a `stop()`. It ends what the promise is of: a timer, a scene in a game, a file
that is loading.

```ghost
import { wait } from "ghost:timer";

async function walk(who) {
    console.log(who, "walks to the door");
    await wait(60000);
    console.log(who, "is there");
}

async function scene() {
    await walk("Ada");
    await walk("Ben");
}

const playing = scene();
playing.stop();
await playing;
console.log("the next level");
// Ada walks to the door
// the next level
```

- **A function stays where it waits** and never goes on. One that is running gets as far as its
  next `await`.
- **What it waits for is stopped as well,** so that the scene and the walk in it end together.
  Something that anything else waits for, too, goes on, and so does what `new Promise()` made.
- **Whoever waits for it goes on,** with `null` as the answer.

`stop()` answers whether there was anything to stop, and `isDone` whether a promise is settled.

## When something fails

What an `async` function fails with comes out of the `await`, and `catch` works as always:

```ghost
import { wait } from "ghost:timer";

async function load(name) {
    await wait(5);
    throw new Error(`there is no ${name}`);
}

try {
    await load("map");
} catch (error) {
    console.log(error.message); // there is no map
}
```

If nobody waits for it, the failure is reported and ends the program, so that it can't get
lost.

## Making a promise

`new Promise()` makes one that you settle yourself, with `resolve(value)` or
`reject(error)`. It is what to use for something that happens at some time, such as a key
that is pressed:

```ghost
import { wait } from "ghost:timer";

const pressed = new Promise();

async function player() {
    await wait(5);
    pressed.resolve("space");
}

player();
console.log("press a key");
console.log(await pressed);
// press a key
// space
```

A promise is settled once. Both methods answer whether it was this call that did it.

## Types

The type of an `async` function is that of what comes out of the `await`:

```ghost
async function price(item: string): number {
    return item.length();
}

console.log(await price("tea")); // 3
```

## Servers

A function that answers requests can be `async`. While one request waits, the server answers others.

```ghost
import "ghost:timer";
import { Route } from "ghost:http";

Route.get("/slow", async (request) => {
    await timer.wait(1000);

    return "That took a while.";
});
```

## When a program ends

A program ends once there is nothing left to run or to wait for. If it waits for a promise
that nothing can settle any more, that is reported.

A file that is imported at the top of another one may wait as well, and the other goes on
after that. One that is imported inside a function can't.
