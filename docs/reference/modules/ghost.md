# ghost:ghost

The language itself, while it runs.

### `version: string`

The version of Ghost.

### `execute(code: string)`

Runs some text as a program.

```ghost
import "ghost:ghost";

ghost.execute("console.log(1 + 2);"); // 3
```

### `identifiers(): list`

Every name that there is at this place.

### `abort(reason: string?)`

Ends the program with a message, and nothing catches that. With `null` it does nothing. For something
that can be caught there is `throw`.
