# Promise

Something that will be known later. An `async` function answers one, and `await` waits for it.

```ghost
import { wait } from "ghost:timer";

async function open(door) {
    await wait(10);

    return `${door} is open`;
}

console.log(await open("the gate")); // the gate is open
```

It needs no import.

### `new Promise()`

A promise that you settle yourself, for something that happens at some time.

```ghost
const pressed = new Promise();
pressed.resolve("space");
console.log(await pressed); // space
```

### `resolve(value = null): boolean`

Settles the promise with a value. The answer is whether it was still open: a promise is settled only once.

### `reject(error: Error): boolean`

Settles the promise with an error, which whoever waits for it gets.

### `stop(): boolean`

Ends what the promise is of. An `async` function stays where it waits and never goes on, and what it waits for is
stopped as well, unless anything else waits for that, too. Whoever waits for the promise goes on with `null`. The
answer is whether it was still open.

```ghost
import { wait } from "ghost:timer";

async function scene() {
    await wait(60000);
    console.log("nobody sees this");
}

const playing = scene();
console.log(playing.stop()); // true
console.log(await playing);  // null
```

### `isDone: boolean`

Whether the promise is settled, however that went.

### `static all(promises: list | map): Promise`

Waits for all of them. The answer has the values in the place of their promises.

```ghost
import { wait } from "ghost:timer";

async function load(name, time) {
    await wait(time);

    return name.toUpperCase();
}

console.log(await Promise.all([load("map", 20), load("music", 5)])); // ["MAP", "MUSIC"]
```

### `static race(promises: list | map): Promise`

Waits for the one that is settled first.

### `toString(): string`

The promise as text.
