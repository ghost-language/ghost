# Result

How a program has ended, and what it has printed. It comes from `run()`, `shell()` and `finish()` of
`ghost:process`.

```ghost
import { shell } from "ghost:process";

const said = await shell("exit 3");
console.log(said.code, said.isOk()); // 3 false
```

### `code: number`

The number that it has ended with. 0 says that all went well. For a program that was stopped with a signal it
is that of the signal and 128, as in a shell.

### `isOk(): boolean`

Whether the code is 0.

### `output: string`

What it has printed, with the end of its last line.

### `bytes(): Bytes`

The same as bytes, for what is no text.

### `errors: string`

What it has written to standard error.
