# Pages

A long list by the page. It comes from `ghost:terminal`.

```ghost
import { Pages } from "ghost:terminal";

const pages = new Pages(["Yuzu", "Citron", "Pomelo"], { size: 2 });
pages.key("right");
console.log(pages.items);  // ["Pomelo"]
console.log(pages.view()); // ○ ●
```

It is an `App`, so it has everything that one has.

### `new Pages(items: list, options: map = {})`

The pages of a list. Options are `size`, how many are on each, and `numbers` to show `2/3` and not dots.

### `items: list`

Those on the page that is open.

### `at: number`

Which page is open, from 0. `go()` opens another.

### `count: number`

How many pages there are.

### `change(items: list)`

Shows another list.

### `go(page: number)`

Opens a page.

### `key(key: string)`

Gives it a key that turns the page.

### `view(): string`

A dot for each page, or the numbers.
