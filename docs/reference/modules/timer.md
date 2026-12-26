# ghost:timer

Waits, and does things later or again and again. Everything else goes on meanwhile.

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

All times are in milliseconds, and may have a fraction.

### `wait(milliseconds: number): Promise`

A promise that is settled after a time.

```ghost
import "ghost:timer";

console.log("ready"); // ready
await timer.wait(20);
console.log("steady"); // steady
```

### `after(milliseconds: number, act: function): Promise`

Calls a function once after a time. The promise gives what the function answers, and `stop()` calls it off.

### `every(milliseconds: number, act: function): Promise`

Calls a function again and again, until `stop()`. The first time is after one such time.

If the function is `async`, the next call waits for this one to end. Calls that were missed because something
took too long are not made up for. When the function fails, so does the promise, and the calls end.

### `now(): number`

How long the program has been running. It is what to measure with, because it never jumps as the time of
day does.

```ghost
import "ghost:timer";

const start = timer.now();
for (let i in 0..1000) { [i, i].sum(); }
const took = timer.now() - start;
console.log(took > 0); // true
```
