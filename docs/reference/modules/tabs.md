# Tabs

Tabs, one for each page of an app. It comes from `ghost:terminal`.

```ghost
import { Tabs } from "ghost:terminal";

const tabs = new Tabs(["Maps", "Towers"], { width: 24 });
tabs.key("right");
console.log(tabs.name); // Towers
```

It is an `App`, so it has everything that one has.

### `new Tabs(names: list, options: map = {})`

Tabs with these names. Options are `width` and `color`.

### `name: string`

The name of the one that is open.

### `names: list`

All names.

### `at: number`

Which one is open, from 0.

### `key(key: string)`

Gives it a key that opens the next one or the one before.

### `view(page: string? = null): string`

The tabs, with a page hanging below them if one is given.
