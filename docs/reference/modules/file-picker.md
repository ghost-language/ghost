# FilePicker

Goes through folders to pick a file. It comes from `ghost:terminal`.

```ghost
import { FilePicker, run } from "ghost:terminal";

async function pickMap() {
    return await run(new FilePicker({ folder: "maps", endings: [".json"] }));
}
```

It is an `App`, so it runs alone or inside another. The answer of `run()` is the path, or `null` if it was left.

### `new FilePicker(options: map = {})`

A picker. Options are `folder` to begin in, `endings` that files need, `hidden` to show files that begin with a
dot, and `height`.

### `file: string?`

The path of the file that was picked, or `null`.

### `folder: string`

The folder that is open.

### `key(key: string)`

Gives it a key: enter opens a folder or picks a file, backspace leaves the folder.

### `paste(text: string)`

Adds a text to what is searched for.

### `mouse(event: map)`

Takes what `mouse()` of an app gets. The wheel moves it.

### `view(): string`

The folder and what is in it.
