# Parts of apps

`ghost:terminal` has the parts that most [apps](apps.md) need. Each of them is an app itself, so
it runs alone or inside another. The app around it puts the part where it should be, and calls its
`key()` with the keys it should have.

```ghost
import { App, Column, List, keyHelp, simulate } from "ghost:terminal";

class Menu extends App {
    private list = new List(["Play", "Options", "Quit"]);

    key(key) {
        if (key == "enter") { this.quit(this.list.item); } else { this.list.key(key); }
    }

    view() {
        return (
            <Column gap={1}>
                {this.list}
                {keyHelp({ "↑/↓": "move", enter: "choose" })}
            </Column>
        );
    }
}

const screen = simulate(new Menu());
await screen.press("down");
console.log(screen);
//   Play
// › Options
//   Quit
//
// ↑/↓ move • enter choose
await screen.press("enter");
console.log(screen.answer);
// Options
```

`examples/gallery.gs` shows all of them in one program.

## Lists

`new List(items, options)` takes a list, or a map whose keys are what is chosen and whose values are
shown.

| Option | |
|---|---|
| `height` | How many are seen at once, which is 8 if nothing is said |
| `search` | `true` to leave only what fits when somebody writes |
| `many` | `true` to choose several, with space |
| `pages` | `true` to turn pages with left and right, with a dot for each |
| `draw` | A function that gets an item and whether it is under the mark, and answers what it looks like |

| Member | |
|---|---|
| `item` | What is under the mark, or `null` |
| `chosen` | All that is ticked, in a list |
| `at`, `go(place)` | Where the mark is, from 0 |
| `change(items)` | Shows something else |

```ghost
import { List } from "ghost:terminal";

const list = new List(["Yuzu", "Citron", "Kumquat", "Pomelo"], { height: 3, many: true });
list.key("down");
list.key(" ");
list.key("down");
list.key("down");
console.log(list.view());
//   ◉ Citron
//   ◯ Kumquat
// › ◯ Pomelo
//   1 more
console.log(list.chosen);
// ["Citron"]
```

An item can take several lines. Then `height` still counts items. Without `search`, `j` and `k` move as
the arrows do, and so they do in a table and a viewport.

## Tables

`new Table(rows, options)` draws what `table()` does, with a mark that moves from row to row. It takes
the same options, and `height` for how many rows are seen at once.

```ghost
import { Table } from "ghost:terminal";

const towns = new Table([
    { town: "Tokyo", people: 37 },
    { town: "Delhi", people: 32 },
    { town: "Cairo", people: 22 },
], { height: 2 });
towns.key("down");
console.log(towns.view());
//   ╭───────┬────────╮
//   │ town  │ people │
//   ├───────┼────────┤
//   │ Tokyo │     37 │
// › │ Delhi │     32 │
//   ╰───────┴────────╯
//   1 more
console.log(towns.item.town);
// Delhi
```

It has `item`, `at`, `go()` and `change()` as a list does.

## Text

`TextField` is one line and `TextArea` several, with the keys that people know: ctrl or alt with an
arrow goes a word further, `ctrl+u` and `ctrl+k` take away what is before and after the cursor.

```ghost
import { TextField } from "ghost:terminal";

const town = new TextField({ suggestions: ["Tokyo", "Toledo"] });
town.key("t");
town.key("o");
town.key("l");
console.log(town.view());
// toledo
town.key("tab");
console.log(town.text);
// Toledo
```

| Option | |
|---|---|
| `text` | What is there to begin with |
| `placeholder` | What is shown as long as there is nothing |
| `width` | How wide it is. A longer line moves with the cursor |
| `isFocused` | `false` for one that does not have the keys, and so shows no cursor. It can be changed later |

A field also has `secret` for passwords, `limit` for how long the text can be, and `suggestions`. An
area has `height`, `numbers` for numbers beside the lines, and `grow` for how high it may get as more is
written. `row` and `column` say where its cursor is. Both have `text`, and `change(text)`
to put another there.

## Much to see

`new Viewport(text, options)` shows a part of a long text, and moves with the arrows, `pageUp`,
`pageDown` and the mouse wheel. It takes `width`, `height`, `bar: false` to leave out the bar at the side, and `numbers: true` for numbers beside
the lines. `top` is its first line, `go(line)` moves it and `share` says how far down it is, from 0 to 1.

`new Pages(items, options)` shows a list by the page. `items` are those of the page that is open, and
`size` says how many that are:

```ghost
import { Column, Pages } from "ghost:terminal";

const pages = new Pages(["Yuzu", "Citron", "Kumquat", "Pomelo", "Lime"], { size: 2 });
pages.key("right");
console.log(<Column>{pages.items}{pages}</Column>);
// Kumquat
// Pomelo
// ○ ● ○
```

With `numbers` it says `2/3` instead of the dots.

`new Tabs(names, options)` has a tab for each page of an app. `name` is the one that is open and `at` its
place. The options are `width` and `color`:

```ghost
import { Tabs } from "ghost:terminal";

const tabs = new Tabs(["Maps", "Towers"], { width: 24 });
tabs.key("right");
console.log(tabs.view());
//  ╭──────╮╭────────╮
//  │ Maps ││ Towers │
// ─┴──────┴┘        └─────
console.log(tabs.name);
// Towers
```

`view()` takes the page that is open, and hangs it below the tabs in a window:

```ghost
import { Tabs } from "ghost:terminal";

const tabs = new Tabs(["Maps", "Towers"], { width: 24 });
console.log(tabs.view("Two maps so far"));
//  ╭──────╮╭────────╮
//  │ Maps ││ Towers │
// ╭┘      └┴────────┴────╮
// │ Two maps so far      │
// ╰──────────────────────╯
```

## Files

`FilePicker` goes through folders and answers the path of a file:

```ghost
import { FilePicker, run } from "ghost:terminal";

async function pickMap() {
    return await run(new FilePicker({ folder: "maps", endings: [".json"] }));
}
```

Enter opens a folder, backspace leaves it, and writing leaves only what fits. The options are
`folder`, `endings`, `hidden` for files that begin with a dot, and `height`.

## Time

| Part | |
|---|---|
| `new Spinner(options)` | Turns as long as something goes on. `kind` is `"dots"`, `"dot"`, `"jump"`, `"line"`, `"points"`, `"pulse"`, `"bounce"`, `"moon"`, `"globe"` or `"monkey"`, and `title` what is beside it. For another there are `frames`, `time` in milliseconds, and `color` |
| `new Stopwatch()` | Counts up. `time` is how many milliseconds it has |
| `new Timer(milliseconds)` | Counts down. `left` is what is left and `isOver` whether that is nothing |

The last two have `start()`, `stop()`, `reset()` and `isGoing`. As apps of their own they start at once,
and space stops them.

`Motion` is a number on its way to another. `to()` sends it off, and `value` is where it is now:

```ghost
import { App, meter, Motion, run } from "ghost:terminal";

class Loading extends App {
    private share = new Motion(0, { time: 600, ease: "spring" });

    key(key) {
        if (key == "q") { this.quit(); } else { this.share.to(this.share.goal + 0.1); }
    }

    view() {
        return meter(this.share.value.clamp(0, 1), { width: 40, color: ["pink", "purple"] });
    }
}
```

`ease` is `"linear"`, `"in"`, `"out"`, `"inOut"` or `"spring"`, which goes a little too far and comes back.
`jump()` is there at once. A motion that is sent somewhere else on its way goes on from where it is.

None of these needs `every()`. While something moves, the app is drawn again by itself.

## Keys

`keyHelp()` writes which keys there are, in one line or with `full: true` below each other:

```ghost
import { keyHelp } from "ghost:terminal";

console.log(keyHelp({ "↑/↓": "move", "ctrl+s": "save", q: "quit" }, { full: true }));
// ↑/↓     move
// ctrl+s  save
// q       quit
```
