# ghost:os

The computer that the program runs on.

### `sleep(milliseconds: number)`

Stops the whole program for a time. In a game, that stops the picture too: use `wait()` of `ghost:timer`
there.

### `args(): list`

What was written after the name of the program when it was started.

### `exit(code: number, message?: string)`

Ends the program. `0` says that all went well. A message is written before that.

### `env: map`

The variables that the program was started with, as in `os.env.HOME`. Changing the map changes nothing else.

### `folder: string`

The folder that somebody has started the program in. Files are looked for in that of the program itself.

### `home: string?`

The folder of whoever has started the program.

### `temp: string`

A folder for files that nobody keeps.

### `name: string`

The system: `linux`, `darwin` for macOS, or `windows`.
