# List

A list with a mark that moves, to choose one item or several. It comes from `ghost:terminal`.

```ghost
import { List } from "ghost:terminal";

const towers = new List({ arrow: "Arrow", frost: "Frost" });
towers.key("down");
console.log(towers.item); // frost
console.log(towers.view());
//   Arrow
// › Frost
```

It is an `App`, so it has everything that one has.

### `new List(items: list | map, options: map = {})`

A list. The keys of a map are what is chosen, and its values what is shown. Options are `height`, `search`,
`many`, `pages` and `draw`, a function that gets an item and whether it is under the mark.

### `item`

What is under the mark, or `null` if there is nothing.

### `chosen: list`

All that is ticked. Without `many` it is what is under the mark.

### `labels: list`

The same as they are shown.

### `found: list`

What fits the search: a map with `value`, `label` and `place` for each.

### `words: string`

What is searched for.

### `at: number`

Where the mark is, from 0. `go()` moves it.

### `height: number`

How many items are seen at once.

### `many: boolean`

Whether several can be chosen.

### `change(items: list | map)`

Shows something else. Nothing is ticked then.

### `go(place: number)`

Moves the mark.

### `toggle()`

Ticks what is under the mark, or takes the tick away.

### `key(key: string)`

Gives it a key: an arrow, `pageUp`, `home`, space to tick, or something to search for.

### `paste(text: string)`

Adds a text to what is searched for.

### `mouse(event: map)`

Takes what `mouse()` of an app gets. The wheel moves it.

### `view(): string`

The items that are seen.
