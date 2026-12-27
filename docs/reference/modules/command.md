# Command

What a program can be told to do where it is started. It comes from `ghost:terminal`.

```ghost
import { Command } from "ghost:terminal";

Command.add("greet {name} {--loud}", "Says hello", ({ name, loud }) => {
    console.log(if (loud) { name.toUpperCase(); } else { name; });
});

await Command.run({ arguments: ["greet", "Ada", "--loud"] }); // ADA
```

### `static add(signature: string, about: string, work: function)`

Adds a command. The signature is its name and what it takes, each in braces: `{name}`, `{name?}` that can be
left out, `{times=3}`, `{...files}` for all that is left, `{--flag}`, `{--tag=}` with a value, `{--tag=misc}`,
`{--tag=*}` for several and `{--t|tag=}` with a short form. After a colon and a space comes what it is about. The
function gets a map of all of them.

### `static run(options?: map): Promise`

Does what the program was told to, and answers what the function does. A mistake or a question for help ends the
program. Options: `name`, `about` and `version` of the program, and `arguments` to take in place of those it
was given.

### `static fail(message: string)`

Ends the program with a message and the code 1.
