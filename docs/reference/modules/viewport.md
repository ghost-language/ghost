# Viewport

A part of a long text, which can be moved. It comes from `ghost:terminal`.

```ghost
import { Viewport } from "ghost:terminal";

const log = new Viewport("one\ntwo\nthree\nfour", { width: 10, height: 2, bar: false });
log.key("end");
console.log(log.view());
// three
// four
```

It is an `App`, so it has everything that one has.

### `new Viewport(text: string = "", options: map = {})`

A view of a text. Options are `width`, `height`, `bar`, which is `false` to leave out the one at the side, and
`numbers` for numbers beside the lines.

### `top: number`

The first line that is seen, from 0. `go()` moves it.

### `last: number`

How far `top` can go.

### `share: number`

How far down it is, from 0 to 1.

### `width: number`

How many columns it takes.

### `height: number`

How many lines are seen.

### `change(text: string)`

Shows another text.

### `go(line: number)`

Moves to a line.

### `resize(width: number, height: number)`

Gives it another size.

### `key(key: string)`

Gives it a key that moves it.

### `mouse(event: map)`

Takes what `mouse()` of an app gets. The wheel moves it.

### `view(): string`

The lines that are seen.
