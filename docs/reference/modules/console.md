# ghost:console

Writes lines, and reads them. It is always there, without an import.

```ghost
console.log("You have", 3, "lives"); // You have 3 lives
```

### `log(...values)`

Writes values on one line, with a blank between them.

### `info(...values)`

Writes a line that begins with `info:`.

### `warn(...values)`

Writes a line that begins with `warning:`, to standard error.

### `error(...values)`

Writes a line that begins with `error:`, to standard error.

### `write(...values)`

Writes values without ending the line.

### `newLine()`

Ends the line.

### `read(prompt?: string): string`

Waits for a line that somebody types, and answers it. `prompt` is written before that. At the end of the
input the answer is `null`.

### `clear()`

Empties the terminal.
