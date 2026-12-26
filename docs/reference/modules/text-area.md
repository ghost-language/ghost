# TextArea

Several lines of text that can be edited, as a part of an app. It comes from `ghost:terminal`.

```ghost
import { TextArea } from "ghost:terminal";

const area = new TextArea({ text: "one\ntwo" });
area.key("enter");
area.write("three");
console.log(area.text);
// one
// two
// three
```

It is an `App`, so it has everything that one has.

### `new TextArea(options: map = {})`

An area. Options are `text`, `placeholder`, `width`, `height`, `numbers` for numbers beside the lines, `grow`
for how high it may get as more is written, and `isFocused`.

### `text: string`

What is written.

### `row: number`

The line that the cursor is in, from 0.

### `column: number`

How many characters of its line are before the cursor.

### `width: number`

How many columns it takes.

### `height: number`

How many lines are seen.

### `placeholder: string`

What is shown as long as nothing is written.

### `isFocused: boolean`

Whether it has the keys, and so shows a cursor.

### `change(text: string)`

Puts another text into it, with the cursor at its end.

### `write(text: string)`

Writes a text where the cursor is.

### `key(key: string)`

Gives it a key: one that writes something, moves the cursor or deletes.

### `paste(text: string)`

Writes a text where the cursor is, with all of its lines.

### `view(): string`

The lines that are seen, with the cursor.
