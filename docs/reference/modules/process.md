# ghost:process

Runs other programs and reads what they print. [Other programs](../../process.md) shows how. `Process` and
`Result` have pages of their own.

```ghost
import { shell } from "ghost:process";

const said = await shell("echo hello");
console.log(said.output.trim()); // hello
```

### `run(program: string, arguments?: list, options?: map): Promise`

Runs a program and answers a promise of its `Result`. What it is given goes into a list of strings and
numbers. Options: `folder` to begin in, `env` for variables, `input` for what it reads, `timeout` in
milliseconds, and `terminal: true` to let it have the terminal.

### `shell(command: string, options?: map): Promise`

Runs a line as somebody would type it, with pipes and the like. It has the options of `run()`. Nothing that
somebody else has written may be put into it.

### `start(program: string, arguments?: list, options?: map): Process`

Starts a program that runs beside this one, and is stopped with it at the latest. Options: `folder`, `env` and
`terminal`.

```ghost
import { start } from "ghost:process";

const sorted = start("sort");
sorted.write("pear\napple\n");
console.log((await sorted.finish()).output.contains("apple")); // true
```
