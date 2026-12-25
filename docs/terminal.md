# In the terminal

`ghost:terminal` makes what a program prints nice to look at.

```ghost
import { box, column, style } from "ghost:terminal";

const title = style({ color: "pink", bold: true });

console.log(box(column([title("Saved"), "3 files, 12 kB"])));
// ╭────────────────╮
// │ Saved          │
// │ 3 files, 12 kB │
// ╰────────────────╯
```

Everything in it answers a string, which may have several lines. So a box can be printed, go
into another box, or be kept for later. Nothing is drawn until it is printed.

## Styles

`style()` answers a function that gives a text its look:

```ghost
import { style } from "ghost:terminal";

const good = style({ color: "green" });
const bad = style({ color: "brightWhite", background: "red", bold: true });

console.log(good("12 passed"), bad(" 1 failed "));
// 12 passed  1 failed
```

| Option | |
|---|---|
| `color`, `background` | A name, or a mix such as `"#ff7eb6"` |
| `bold`, `dim`, `italic`, `underline`, `strike`, `reverse` | `true` or `false` |

Styles can be inside each other. What the inner one does not say is as the outer one says.

The names are `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white` and
`gray`, and `brightRed` and so on. These are the colours that the reader has chosen for their
terminal, so they always go well with the rest of it. `orange`, `pink`, `purple` and `teal`
are the same everywhere.

`gradient()` goes from one colour to the next:

```ghost
import { gradient } from "ghost:terminal";

console.log(gradient("G H O S T", ["pink", "purple", "teal"]));
// G H O S T
```

**Where there is no colour, there is none.** A terminal that shows fewer colours gets the
nearest it has. In a file, a pipe or a test, a styled text is just the text. `NO_COLOR` turns
colour off and `FORCE_COLOR` turns it on.

## Boxes

`box()` puts a line around something:

```ghost
import { box } from "ghost:terminal";

console.log(box("Ghost 1.0 is out!", { title: "News", padding: 1, border: "double" }));
// ╔═ News ══════════════╗
// ║                     ║
// ║  Ghost 1.0 is out!  ║
// ║                     ║
// ╚═════════════════════╝
```

| Option | |
|---|---|
| `border` | `"rounded"`, `"square"`, `"thick"`, `"double"`, `"ascii"` or `"none"` |
| `color` | The colour of the border |
| `background` | The colour behind what is in it |
| `title` | A text in the line at the top |
| `padding` | Lines above and below, with twice as many columns at the sides, which looks the same. `[1, 4]` sets both. It is `[0, 1]` if nothing is said |
| `width`, `height` | The size of the whole box. It gets higher if there is more in it |
| `align` | `"left"`, `"center"` or `"right"` |

Text that is too wide for the box goes on in the next line. A box is never wider than the
terminal.

## Rows and columns

`row()` puts things beside each other and `column()` below each other:

```ghost
import { box, column, row } from "ghost:terminal";

const isLate = false;

const stats = row([box("12\nhits"), box("3\nmisses"), box("80%\naccuracy")], { gap: 1 });
console.log(column([
    "Your game",
    stats,
    isLate ? "Time for bed." : null,
], { align: "center" }));
//            Your game
// ╭──────╮ ╭────────╮ ╭──────────╮
// │ 12   │ │ 3      │ │ 80%      │
// │ hits │ │ misses │ │ accuracy │
// ╰──────╯ ╰────────╯ ╰──────────╯
```

`null` is left out, so a part can be there or not. `gap` is how much room there is between
the parts. `align` is `"top"`, `"center"` or `"bottom"` in a row, and `"left"`, `"center"` or
`"right"` in a column.

## Tables

`table()` takes a list with a map for each row. The keys are the names of the columns:

```ghost
import { table } from "ghost:terminal";

const towers = [
    { name: "Arrow", cost: 100, range: 3 },
    { name: "Frost", cost: 250, range: 2.5 },
    { name: "Bank", cost: 400 },
];

console.log(table(towers));
// ╭───────┬──────┬───────╮
// │ name  │ cost │ range │
// ├───────┼──────┼───────┤
// │ Arrow │  100 │     3 │
// │ Frost │  250 │   2.5 │
// │ Bank  │  400 │       │
// ╰───────┴──────┴───────╯

console.log(table(towers, { columns: { name: "Tower", cost: "Price" }, border: "none" }));
// Tower  Price
// Arrow    100
// Frost    250
// Bank     400
```

A row can be a list as well. Then `columns` is a list of names, or left out for a table
without any. Columns with only numbers in them, such as `12`, `$1.50` or `40%`, have them at
the right.

| Option | |
|---|---|
| `columns` | The names of the columns, or a map with a name for each key. Other keys are not shown |
| `border`, `color` | As for a box |
| `lines` | `true` for a line between all rows |
| `width` | How wide it may be. Text in the widest columns goes on in the next line |

## Lists and trees

```ghost
import { bullets, tree } from "ghost:terminal";

console.log(bullets(["flour", "eggs", ["two large ones", "or three small ones"], "milk"]));
// • flour
// • eggs
//   • two large ones
//   • or three small ones
// • milk

console.log(bullets(["Mix it", "Bake it"], { numbered: true }));
// 1. Mix it
// 2. Bake it

console.log(tree({ "my-game": { src: ["main.gs", { towers: ["arrow.gs", "frost.gs"] }], size: "2 MB" } }));
// my-game
// ├ src
// │ ├ main.gs
// │ ╰ towers
// │   ├ arrow.gs
// │   ╰ frost.gs
// ╰ size: 2 MB
```

`bullets()` also has `marker`, for something else than `•`, and `color` for the markers.

## Charts

```ghost
import { bars, sparkline } from "ghost:terminal";

console.log(bars({ tea: 12, coffee: 30, water: 7.5 }, { width: 30, color: "teal" }));
// tea    ███████▋ 12
// coffee ███████████████████ 30
// water  ████▊ 7.5

console.log("This week:", sparkline([3, 5, 4, 8, 12, 9, 2]));
// This week: ▂▃▂▅█▆▁
```

## Markdown and code

`markdown()` shows a text in Markdown, and `code()` a program in Ghost with its colours:

```ghost
import { code, markdown } from "ghost:terminal";

console.log(markdown("# Help\n\nType a **command**:\n\n- `run` starts it\n- `quit` ends it"));
// Help
//
// Type a command:
//
// • run starts it
// • quit ends it

console.log(code("let answer = 42;"));
// let answer = 42;
```

It knows headings, lists, tasks, quotes, tables, code, links and rules. Text is at most 80
characters wide, or as wide as `width` says.

## Measuring text

The length of a string is not how wide it looks: styles take no room, and `東` takes twice as
much as `a`. These know:

```ghost
import { measure, strip, style, truncate, wrap } from "ghost:terminal";

const bold = style({ bold: true });

console.log(measure("東京"), measure(bold("Tokyo")));
// 4 5
console.log(truncate("The quick brown fox", 10));
// The quick…
console.log(wrap("The quick brown fox", 10));
// The quick
// brown fox
console.log(strip(bold("bold")) == "bold");
// true
```

`terminal.width` and `terminal.height` say how large the terminal is. Anywhere else they are
80 and 24:

```ghost
import "ghost:terminal";

console.log("=".repeat(terminal.width / 2));
// ========================================
```

Questions, progress and whole programs are in [Questions and apps](apps.md).
