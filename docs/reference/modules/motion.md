# Motion

A number on its way to another. It comes from `ghost:terminal`.

```ghost
import { Motion } from "ghost:terminal";

const share = new Motion(0, { time: 600, ease: "spring" });
share.to(1);
console.log(share.goal, share.isMoving); // 1 true
share.jump(0.5);
console.log(share.value); // 0.5
```

It is an `App`, so it has everything that one has.

### `new Motion(value: number = 0, options: map = {})`

A number that rests. Options are `time` in milliseconds, and `ease`, which is `"linear"`, `"in"`, `"out"`,
`"inOut"` or `"spring"`.

### `value: number`

Where it is now. While it moves, the app is drawn again by itself.

### `goal: number`

Where it goes.

### `isMoving: boolean`

Whether it is on its way.

### `to(target: number)`

Sends it to another number, from where it is.

### `jump(value: number)`

Puts it there at once.

### `view(): string`

The number as text.
