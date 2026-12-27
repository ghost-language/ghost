# Questions and apps

`ghost:terminal` also asks questions, shows how far something has got, and runs whole programs
in the terminal. [In the terminal](terminal.md) has what makes them look nice.

## Questions

```ghost
import { ask, choose, confirm } from "ghost:terminal";

const name = await ask("What is your name?");
const level = await choose("How hard?", ["Easy", "Normal", "Hard"]);

if (await confirm("Start?")) {
    console.log(name, level);
}
```

Once a question is answered, one line of it stays:

```text
✓ What is your name? Casper
? How hard?
› Easy
  Normal
  Hard
```

Escape leaves a question. `ask()` and `choose()` then answer `null`, and `confirm()` answers
`false`.

`ask()` takes these options:

| Option | What it does |
|---|---|
| `default` | The answer if nothing is written |
| `placeholder` | What is shown as long as nothing is written |
| `text` | What is there already, to be changed |
| `secret` | Shows dots, for a password |
| `check` | A function that gets the text, and answers what is wrong with it or `null` |

```ghost
import { ask, simulate } from "ghost:terminal";

function checkPort(text) {
    const port = text.toNumber();
    if (port == null or port < 1024) {
        return "a number from 1024 on";
    }
}

const screen = simulate(() => ask("Which port?", { check: checkPort }));

await screen.type("80\n");
console.log(screen);
// ? Which port?
// › 80
//   a number from 1024 on
```

A check can be `async`. The question goes on once it has answered.

`choose()` takes a list, or a map whose keys are the answers. Writing something leaves only what
fits it, so a long list is searched the same way as a short one. With `many`, space marks an
item and the answer is a list. `height` says how many lines are shown at once, which is 8 if
nothing does.

```ghost
import { choose, simulate } from "ghost:terminal";

const towers = { arrow: "Arrow", frost: "Frost", cannon: "Cannon" };
const screen = simulate(() => choose("Which towers?", towers, { many: true }));

await screen.press(" ", "down", "down", " ");
console.log(screen);
// ? Which towers?
//   ◉ Arrow
//   ◯ Frost
// › ◉ Cannon

await screen.press("enter");
console.log(screen.answer);
// ["arrow", "cannon"]
```

`confirm()` takes `default`, which is what enter answers. That is `true` if nothing else is said.

Without a terminal, such as when input comes from a file, a question reads a line instead. So a
program that asks also works in a script.

## Taking a while

`progress()` goes around what a loop goes through, and shows how far the loop has got:

```ghost
import { progress } from "ghost:terminal";

let sum = 0;
for (let number in progress([1, 2, 3], "Adding")) {
    sum += number;
}
console.log(sum);
// 6
```

```text
Adding ━━━━━━━━━━━━━━━━━━━━ 66% 2/3
```

It takes a list or a [generator](generators.md). How many a generator has nobody knows, so
that only counts. What the loop prints goes above the bar. A loop that is left with `break`
leaves its bar on the last line until the program ends.

`spin()` turns a spinner while something goes on, and answers what that answers:

```ghost
import { wait } from "ghost:timer";
import { spin } from "ghost:terminal";

async function save() {
    await wait(20);

    return "3 files";
}

const saved = await spin("Saving", save);
```

A bar and a spinner are for people to look at. In a file or a pipe `progress()` writes nothing
and `spin()` only its title.

## Apps

An app is a class that extends `App`. It keeps what it knows in its fields, and `view()` answers
what that looks like:

```ghost
import { App, Box, run, Text, style, simulate } from "ghost:terminal";

const Title = style({ color: "pink", bold: true });

class Counter extends App {
    count = 0;

    key(key) {
        switch (key) {
            case "up" { this.count += 1; }
            case "down" { this.count -= 1; }
            case "q" { this.quit(this.count); }
        }
    }

    view() {
        return (
            <Box>
                <Title>Counter</Title>
                {this.count} so far
                <Text dim>q to end</Text>
            </Box>
        );
    }
}

const screen = simulate(new Counter());
await screen.press("up", "up");
console.log(screen);
// ╭──────────╮
// │ Counter  │
// │ 2 so far │
// │ q to end │
// ╰──────────╯
```

In a terminal, `await run(new Counter())` runs it, and answers what `quit()` was given. There is
nothing to do to draw it again: that happens after each key, and after anything else that goes
on in the program. Only the lines that changed are written, so nothing flickers.

These are the methods an app can have. All but `view()` can be left out, and all but `view()` can
be `async`: the app goes on answering keys while one waits.

| Method | When it is called |
|---|---|
| `view()` | To draw the app. It answers a string |
| `start()` | Once, when the app begins |
| `key(key)` | A key was pressed |
| `paste(text)` | A text was pasted |
| `mouse(event)` | The mouse did something, if `run()` was asked for it |
| `resize(width, height)` | The terminal has another size |
| `focused(isFocused)` | Its window has the keyboard now, or has it no more |
| `release(key)` | A key was let go, if `run()` was asked for it and the terminal can tell |
| `interrupt()` | Ctrl-C was pressed. If the app has no such method, the program ends |

And these it has already:

| Method | What it does |
|---|---|
| `quit(answer)` | Ends the app |
| `every(milliseconds, work)` | Calls a function again and again until the app ends, or until `stop()` of what it answers |
| `window(options)` | Changes what `run()` was told, such as `{ fullScreen: true }` |
| `suspend()` | Gives the terminal back to the shell until somebody writes `fg` |
| `isRunning` | Whether it runs |

`run()` takes these options:

| Option | What it does |
|---|---|
| `fullScreen` | Uses the whole terminal, and gives back what was on it afterwards |
| `mouse` | Calls `mouse()` with `action`, `button`, `column` and `row` |
| `title` | The title of the window |
| `color`, `background` | The colours of the terminal itself |
| `progress` | How far the program has got, from 0 to 1, for terminals that show it beside their name or in the dock. `true` if nobody knows |
| `releases` | Calls `release()` too, and tells apart keys that are the same without it, such as `ctrl+i` and `tab` |
| `keep` | `false` takes the app away once it ends. Otherwise the last of it stays |

All of it is as it was once the app has ended. While it runs, `this.window()` takes the same options but
for `keep`:

```ghost
import { App, run } from "ghost:terminal";

class Build extends App {
    private share = 0;

    start() {
        this.every(100, () => {
            this.share += 0.05;
            this.window({ title: `Building ${(this.share * 100).round()}%`, progress: this.share.clamp(0, 1) });
            if (this.share >= 1) { this.quit(); }
        });
    }

    view() { return "Building"; }
}

async function build() { await run(new Build(), { title: "Building" }); }
```

What `console.log()` prints goes above the app. With `fullScreen` it comes once the app has ended.
If anything fails, the terminal is given back before the report is printed.

### Keys

A key is called what it writes: `"a"`, `"A"`, `"?"`, `" "`. The others are `enter`, `tab`, `escape`,
`backspace`, `delete`, `insert`, `up`, `down`, `left`, `right`, `home`, `end`, `pageUp`, `pageDown`
and `f1` to `f12`. `ctrl+`, `alt+` and `shift+` go before them, in that order: `"ctrl+s"`,
`"alt+left"`, `"shift+tab"`.

### The cursor

An app has no cursor of its own, and a `TextField` draws one. For the real one, which the terminal
shows and lets blink, give it to a letter: `style({ cursor: "bar" })(" ")`. It is `"block"`, `"underline"`,
`"bar"`, or `true` for the one the reader has chosen, and `blink` says whether it blinks. There is one, so
only the first is seen.

### Input from another program

Keys come from the terminal even if the input does not. So `git log | ghost view.gs` can read all of its
input and then run an app about it. `examples/terminal/apps/pipe.gs` does that.

### Apps in apps

An app is a value like any other, so one can be a part of another. That puts it where it wants it,
in `{` and `}`, and gives it the keys it should have. `TextField` is a line that can be edited, and
[Parts of apps](parts.md) has all the others, such as lists, tables, tabs and spinners:

```ghost
import { App, Column, simulate, TextField } from "ghost:terminal";

class Notes extends App {
    field = new TextField({ placeholder: "a note" });
    notes = [];

    key(key) {
        if (key == "enter") {
            this.notes.push(this.field.text);
            this.field.change("");
        } else {
            this.field.key(key);
        }
    }

    view() {
        return (
            <Column>
                {this.notes}
                {"> "}{this.field}
            </Column>
        );
    }
}

const screen = simulate(new Notes());
await screen.type("buy milk\ncall Bo\n");
console.log(screen);
// buy milk
// call Bo
// > a note
```

An app can also `run()` another, or ask a question. That has the screen and the keys until it
ends:

```ghost
import { App, confirm, simulate } from "ghost:terminal";

class Editor extends App {
    async key(key) {
        if (key == "q" and await confirm("Leave without saving?", { default: false })) {
            this.quit();
        }
    }

    view() {
        return "some text";
    }
}

const screen = simulate(new Editor());
await screen.press("q", "y");
console.log(screen.isRunning);
// false
```

`examples/terminal/apps` has the examples of Bubble Tea, written in Ghost: from a countdown to
windows that can be dragged around.

## Testing

`simulate()` takes an app, or a function that asks questions, and plays the terminal for it. So
apps can be [tested](testing.md) anywhere:

```ghost
import { test } from "ghost:test";
import { ask, confirm, simulate } from "ghost:terminal";

async function register() {
    const name = await ask("Name?");

    return if (await confirm(`Are you ${name}?`)) { name; } else { null; };
}

test("somebody registers", async () => {
    const screen = simulate(register);
    await screen.type("Bo\n");
    assert screen.text.contains("Are you Bo?");
    await screen.press("y");
    assert screen.answer == "Bo";
});
```

| Member | What it does |
|---|---|
| `press(...keys)` | Presses keys |
| `type(text)` | Presses the keys that write a text |
| `paste(text)` | Pastes a text |
| `click(column, row)` | Presses the left button and lets it go |
| `resize(width, height)` | Changes the size |
| `text` | What is on the screen, without styles |
| `isRunning` | Whether it still runs |
| `answer` | What it answered |
| `width`, `height` | The size, 80 by 24 unless `simulate(app, { width, height })` says so |

The first five have to be `await`ed. An error in the app is thrown there. One screen can be played
at a time: another `simulate()` takes the place of the one before.
