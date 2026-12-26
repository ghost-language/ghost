# TextField

A line of text that can be edited, as a part of an app. It comes from `ghost:terminal`.

```ghost
import { App, simulate, TextField } from "ghost:terminal";

class Search extends App {
    field = new TextField({ placeholder: "a name" });

    key(key) { this.field.key(key); }
    view() { return `Search: ${this.field.view()}`; }
}

const screen = simulate(new Search());
await screen.type("Ada");
console.log(screen.text); // Search: Ada
```

It is an `App` too, so it has everything that one has.

### `new TextField(options: map = {})`

A field. Options are `text`, `placeholder`, `secret`, `width`, `limit`, `suggestions` and `isFocused`.

### `text: string`

What is written.

### `cursor: number`

How many characters are before the cursor.

### `placeholder: string`

What is shown as long as nothing is written.

### `secret: boolean`

Whether it shows dots instead of the text.

### `width: number?`

How many columns it takes, or `null` for as many as it needs. A longer text moves with the cursor.

### `limit: number?`

How many characters can be written, or `null` if that is open.

### `suggestions: list`

What may be meant. The first that begins like the text is shown behind it, and tab takes it.

### `isFocused: boolean`

Whether it has the keys, and so shows a cursor.

### `change(text: string)`

Puts another text into it, with the cursor at its end.

### `write(text: string)`

Writes a text where the cursor is.

### `key(key: string)`

Gives it a key: one that writes something, moves the cursor or deletes.

### `paste(text: string)`

Writes a text where the cursor is, on one line.

### `view(): string`

The line with its cursor.
