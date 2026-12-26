# Table

A table with a mark that moves from row to row. It comes from `ghost:terminal`.

```ghost
import { Table } from "ghost:terminal";

const towns = new Table([{ town: "Tokyo", people: 37 }, { town: "Delhi", people: 32 }]);
towns.key("down");
console.log(towns.item.town); // Delhi
```

It is an `App`, so it has everything that one has.

### `new Table(rows: list, options: map = {})`

A table. It has the options of `table()`, and `height`.

### `item`

The row under the mark, or `null` if there is none.

### `at: number`

Where the mark is, from 0. `go()` moves it.

### `height: number`

How many rows are seen at once.

### `change(rows: list)`

Shows other rows.

### `go(place: number)`

Moves the mark.

### `key(key: string)`

Gives it a key that moves the mark.

### `mouse(event: map)`

Takes what `mouse()` of an app gets. The wheel moves it.

### `view(): string`

The rows that are seen, with the names of the columns.
