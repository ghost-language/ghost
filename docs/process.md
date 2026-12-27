# Other programs

`ghost:process` runs programs that are on the computer, and reads what they print.

```ghost
import { run } from "ghost:process";

const status = await run("git", ["status", "--short"]);
if (status.isOk()) {
    console.log(status.output);
}
```

What a program is given goes into a list, one thing in each place. So a file with a space in its name is no
problem, and nothing that somebody else has written can turn into a command.

| Of a result | |
|---|---|
| `isOk()` | Whether the program says that all went well, which is code 0 |
| `code` | The number that it has ended with |
| `output` | What it has printed. `bytes()` is the same as `Bytes`, for what is no text |
| `errors` | What it has written to standard error |

A program that fails is an answer as well, so look at `isOk()`. `run()` itself fails if there is no such program.

| Option | |
|---|---|
| `folder: "maps"` | Where the program begins, which is otherwise the folder of yours. `os.folder` is the one that somebody has started yours in |
| `env: { MODE: "fast" }` | Added to the variables that it gets from yours. `null` takes one away |
| `input: "text"` | What it reads, as a string or `Bytes` |
| `timeout: 5000` | Stops it after so many milliseconds, and fails |
| `terminal: true` | Gives it the terminal, as an editor needs. Then nothing is in the result but the code |

Several can run at the same time:

```ghost
import { run } from "ghost:process";

const songs = ["intro", "battle", "credits"];
await Promise.all(songs.map((name) => run("ffmpeg", ["-i", `${name}.wav`, `${name}.ogg`])));
```

Whoever stops the promise stops the program, and no program that was started outlives yours.

## The shell

`shell()` runs a line as somebody would type it, with pipes and all the rest:

```ghost
import { shell } from "ghost:process";

const count = await shell("ls | wc -l");
```

It is `sh` that reads it, and `cmd` on Windows. Never put anything into such a line that comes from somebody else:
use `run()` for that.

## Beside yours

`start()` answers a `Process` at once, which goes on while your program does something else:

```ghost
import { start } from "ghost:process";

const server = start("npm", ["run", "dev"]);
let line = await server.readLine();
while (line != null and !line.contains("ready")) { line = await server.readLine(); }

console.log("It is up.");
server.stop();
```

| Of a process | |
|---|---|
| `readLine()` | The next line that it prints, and `null` after the last |
| `eachLine(work)` | Calls a function with every line there is to come |
| `write("text")` | Sends it something to read |
| `finish()` | Says that there is nothing more to read, waits for the end, and has the same result as `run()` |
| `stop()` | Asks it to end, and makes it if it doesn't within five seconds |
| `isRunning`, `id` | |

## From an app

An app of `ghost:terminal` can hand the terminal to another program, and goes on where it was once that has ended:

```ghost
import "ghost:os";
import { run } from "ghost:process";
import { App } from "ghost:terminal";

class Notes extends App {
    async key(key) {
        if (key == "e") { await run(os.env.EDITOR ?? "vim", ["notes.txt"], { terminal: true }); }
    }

    view() { return "Press e to write"; }
}
```

## The computer itself

`ghost:os` knows where your program runs:

```ghost
import "ghost:os";

const port = os.env.PORT ?? 3000; // a variable that somebody may have set
console.log(os.folder);           // the folder that they are in
console.log(os.home);             // their own
console.log(os.temp);             // one for files that nobody keeps
console.log(os.args());           // the program, and what it was given
```

`os.exit(1)` ends it with a code of its own. `console.error()` and `console.warn()` write to standard error, so what a
program prints with `console.log()` can go on to another. To read what a program is given, there is
[`Command`](commands.md).
