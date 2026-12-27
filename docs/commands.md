# Commands and options

A program that is used from a terminal says what it can be told to do, and `ghost:terminal` does the rest: it reads what
somebody has written, explains mistakes, and writes the page of help.

```ghost
import { Command } from "ghost:terminal";

Command.add("greet {name} {--loud}", "Says hello", ({ name, loud }) => {
    const greeting = `Hello, ${name}!`;
    console.log(if (loud) { greeting.toUpperCase(); } else { greeting; });
});

Command.add("wave {times=3}", "Waves", ({ times }) => console.log("~".repeat(times)));

await Command.run({ name: "party", version: "1.0.0", about: "Makes people feel welcome." });
```

```
$ ghost party.gs greet Ada --loud
HELLO, ADA!

$ ghost party.gs

  party 1.0.0
  Makes people feel welcome.

  Usage
    party <command>

  Commands
    greet <name>    Says hello
    wave [times]    Waves

  Options
    -h, --help      Shows this
    -v, --version   Shows the version

$ ghost party.gs gret Ada
error: `party` has no command `gret`
help: did you mean `party greet`?
```

## What a command takes

Before the braces is its name, and in each pair of them is one thing that it takes. The function gets all of them in
one map.

| Written | What somebody writes | |
|---|---|---|
| `{name}` | `Ada` | Has to be there |
| `{name?}` | | Is `null` if it is left out |
| `{times=3}` | `5` | Is 3 if it is left out |
| `{...files}` | `a.gs b.gs` | All that is left, at least one. `{...files?}` can be empty |
| `{--loud}` | `--loud` | `true` or `false` |
| `{--tag=}` | `--tag home`, `--tag=home` | Takes a value, and is `null` without the option |
| `{--tag=misc}` | | Is `misc` without the option |
| `{--tag=*}` | `--tag a --tag b` | A list of all of them |
| `{--t|tag=}` | `-t home` | Has a short form of one letter |

- **Where a default is a number,** only a number is taken, and that is what the function gets. Everything else is a
  string.
- **`{--dry-run}`** is `dryRun` in the map.
- **What it is about** comes after a colon and a space, and is on the page about the command:

```ghost
import { Command } from "ghost:terminal";

const signature = "
    add {text: What it says}
        {--t|tag=misc: What it is about}
        {--pin: Keeps it at the top}
";
Command.add(signature, "Writes a note", ({ text, tag, pin }) => console.log(text, tag, pin));

await Command.run({ arguments: ["add", "Buy milk", "-t", "home"] }); // Buy milk home false
```

Options can stand anywhere after the name of the command. After `--` nothing is an option any more.

## Several words

A name can have more than one word, as in `remote add {url}`. `notes remote --help` then lists all that begin with
`remote`.

Without a name, a command is what the program does by itself:

```ghost
import { Command } from "ghost:terminal";

Command.add("{file} {--width=80}", "Draws a picture", ({ file, width }) => console.log(file, width));

await Command.run({ arguments: ["cat.png", "--width", 40] }); // cat.png 40
```

## Running it

`Command.run()` reads what the program was given, calls the function and waits for it. What that gives back is the
answer. If somebody has made a mistake, or only wanted to see the help, the program ends there: with 2 after a mistake
and 0 otherwise.

| Option | |
|---|---|
| `name: "notes"` | What the program is called, which is otherwise the name of its file |
| `about: "Keeps notes."` | At the top of the page of help |
| `version: "1.0.0"` | For `--version` |
| `arguments: ["add", "x"]` | Takes these, and not what the program was given |

`Command.fail("there is no note 7")` ends the program with a message and the code 1. An error that nobody catches is a
mistake in the program, and is reported like any other.

`examples/notes.gs` is a whole program with three commands.
