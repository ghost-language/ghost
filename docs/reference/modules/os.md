# ghost:os

The computer that the program runs on.

### `sleep(milliseconds: number)`

Stops the whole program for a time. In a game, that stops the picture too: use `wait()` of `ghost:timer`
there.

### `args(): list`

What was written after the name of the program when it was started.

### `exit(code: number, message?: string)`

Ends the program. `0` says that all went well. A message is written before that.

### `name: string`

The system: `linux`, `darwin` for macOS, or `windows`.
