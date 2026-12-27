# In the terminal

`ghost:terminal` makes what a program prints nice to look at.

```ghost
import { Box, style } from "ghost:terminal";

const Title = style({ color: "pink", bold: true });

console.log(
    <Box>
        <Title>Saved</Title>
        3 files, 12 kB
    </Box>
);
// ╭────────────────╮
// │ Saved          │
// │ 3 files, 12 kB │
// ╰────────────────╯
```

A layout is made of [tags](tags.md). Each of them answers a string, which may have several lines,
and so does everything else here. So a box can be printed, go into another box, or be kept for
later. Nothing is drawn until it is printed.

## Styles

`style()` answers a function that gives a text its look. It can be called, or used as a tag:

```ghost
import { style } from "ghost:terminal";

const good = style({ color: "green" });
const bad = style({ color: "brightWhite", background: "red", bold: true });

console.log(good("12 passed"), bad(" 1 failed "));
// 12 passed  1 failed
```

For a look that is needed once, there is `<Text>`, whose attributes are the same options:

```ghost
import { Text } from "ghost:terminal";

console.log(<Text color="green" bold>12 passed</Text>);
// 12 passed
```

| Option | |
|---|---|
| `color`, `background` | A name, a mix such as `"#ff7eb6"`, or a number from 0 to 255 for those that terminals count |
| `bold`, `dim`, `italic`, `underline`, `strike`, `reverse` | `true` or `false` |
| `cursor`, `blink` | Where an app wants the cursor of the terminal, in [Apps](apps.md#the-cursor) |

Styles can be inside each other. What the inner one does not say is as the outer one says.

The names are `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white` and
`gray`, and `brightRed` and so on. These are the colours that the reader has chosen for their
terminal, so they always go well with the rest of it. `orange`, `pink`, `purple` and `teal`
are the same everywhere.

`gradient()` goes from one colour to the next, and `blend()` answers the colours in between:

```ghost
import { blend, gradient } from "ghost:terminal";

console.log(gradient("G H O S T", ["pink", "purple", "teal"]));
// G H O S T
console.log(blend(["#ff7eb6", "#7d56f4"], 4));
// ["#ff7eb6", "#d277cd", "#a76ae2", "#7d56f4"]
```

A gradient can also cross a text of several lines at an angle: `{ angle: 90 }` goes from the top to the
bottom, and `45` from one corner to the other.

`isDark` says whether the terminal is dark, and `colors` how many colours it has: 16777216, 256, 16 or
0. So a program can choose what goes well with either:

```ghost
import { style, isDark } from "ghost:terminal";

const quiet = style({ color: if (isDark) { "#a0aec0"; } else { "#4a5568"; } });
console.log(quiet("Nothing has changed."));
// Nothing has changed.
```

A terminal that does not say counts as dark.

**Where there is no colour, there is none.** A terminal that shows fewer colours gets the
nearest it has. In a file, a pipe or a test, a styled text is just the text. `NO_COLOR` turns
colour off and `FORCE_COLOR` turns it on.

## Layouts

A style can also say how much room something takes, and what is around it:

```ghost
import { style } from "ghost:terminal";

const card = style({ border: "rounded", padding: [1, 3], width: 24, align: "center" });

console.log(card("Are you sure?"));
// ╭──────────────────────╮
// │                      │
// │    Are you sure?     │
// │                      │
// ╰──────────────────────╯
```

| Option | |
|---|---|
| `padding` | Room inside. A number is for the lines above and below, with twice as many columns at the sides, which looks the same. `[1, 4]` sets both, and `{ left: 2 }` one side |
| `margin` | Room outside, said in the same ways |
| `border` | `"rounded"`, `"square"`, `"thick"`, `"double"`, `"ascii"`, `"none"`, or one of your own |
| `borderColor` | The colour of the border, or a list to go from one to the next around it |
| `borderTurn` | How far a list of colours is turned, from 0 to 1, which makes it run around |
| `title` | A text in the line at the top |
| `width`, `height` | The size with the border, but without the margin. It gets higher if there is more in it |
| `align` | `"left"`, `"center"` or `"right"` |
| `vertical` | `"top"`, `"center"` or `"bottom"` |
| `fill` | What is in the room that is left, again and again |
| `fillColor` | The colour of that |

Text that is too wide goes on in the next line. Nothing is ever wider than the terminal.

The options are a map like any other. So a definition has a name, and another can begin with it:

```ghost
import { Row, style } from "ghost:terminal";

const button = { padding: [0, 3], color: "white", background: "gray" };
const Button = style(button);
const Chosen = style({ ...button, background: "magenta", underline: true });

console.log(
    <Row gap={2}>
        <Chosen>Yes</Chosen>
        <Button>Maybe</Button>
    </Row>
);
//    Yes        Maybe
```

A border of your own is a map with a character for each side. A side that is left out is not
drawn. `borders` has the characters of the others, to begin with:

```ghost
import { Row, style, borders } from "ghost:terminal";

const heading = style({ border: { bottom: "─" } });
const note = style({ border: { left: "┃" }, padding: { left: 1 } });
const Closed = style({ border: { ...borders.rounded, bottomLeft: "┴", bottomRight: "┴" }, padding: [0, 1] });
const Open = style({ border: { ...borders.rounded, bottom: " ", bottomLeft: "┘", bottomRight: "└" }, padding: [0, 1] });

console.log(heading("Fruits to try"));
// Fruits to try
// ─────────────
console.log(note("Yuzu\nCitron"));
// ┃ Yuzu
// ┃ Citron
console.log(<Row><Open>One</Open><Closed>Two</Closed><Closed>Three</Closed></Row>);
// ╭─────╮╭─────╮╭───────╮
// │ One ││ Two ││ Three │
// ┘     └┴─────┴┴───────┴
```

The corners are `topLeft`, `topRight`, `bottomLeft` and `bottomRight`.

`<Overlay>` puts everything in it in front of the first thing in it, in the middle if nothing is said.
`align` and `vertical` move it to a side, and `column` and `row` to a place that is counted from 0:

```ghost
import { Box, Text, Overlay } from "ghost:terminal";

console.log(
    <Overlay>
        <Text width={30} height={5} fill="~ " />
        <Box>Land!</Box>
    </Overlay>
);
// ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~
// ~ ~ ~ ~ ~ ╭───────╮ ~ ~ ~ ~ ~
// ~ ~ ~ ~ ~ │ Land! │ ~ ~ ~ ~ ~
// ~ ~ ~ ~ ~ ╰───────╯ ~ ~ ~ ~ ~
// ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~
```

`examples/gloss.gs` is a whole page of these, with tabs, a dialog, lists and a status bar.

## Boxes

`<Box>` is the short way to put a line around something:

```ghost
import { Box } from "ghost:terminal";

console.log(<Box title="News" padding={1} border="double">Ghost 1.0 is out!</Box>);
// ╔═ News ══════════════╗
// ║                     ║
// ║  Ghost 1.0 is out!  ║
// ║                     ║
// ╚═════════════════════╝
```

Its attributes are the options of a style. If nothing is said, the border is `"rounded"` and the padding
`[0, 1]`.

## Rows and columns

`<Row>` puts things beside each other and `<Column>` below each other:

```ghost
import { Box, Row, Column } from "ghost:terminal";

const stats = { hits: 12, misses: 3, accuracy: "80%" };
const isLate = false;

console.log(
    <Column align="center">
        Your game
        <Row gap={1}>
            {stats.keys().map(name => (
                <Box>
                    {stats[name]}
                    {name}
                </Box>
            ))}
        </Row>
        {if (isLate) { "Time for bed." }}
    </Column>
);
//            Your game
// ╭──────╮ ╭────────╮ ╭──────────╮
// │ 12   │ │ 3      │ │ 80%      │
// │ hits │ │ misses │ │ accuracy │
// ╰──────╯ ╰────────╯ ╰──────────╯
```

`null` is left out, so a part can be there or not. The items of a list are parts by themselves. `gap` is
how much room there is between the parts. `align` is `"top"`, `"center"` or `"bottom"` in a row, and `"left"`, `"center"` or
`"right"` in a column.

Text and what touches it are one part, however they are written: `{count} so far` is one line, and
`<Good>12</Good> passed` too. What is on a line of its own in the program is a part of its own.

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
| `border`, `borderColor` | The name of a border, and its colour |
| `lines` | `true` for a line between all rows |
| `width` | How wide it may be. Text in the widest columns goes on in the next line |
| `fill` | `true` to be that wide even if it needs less |
| `style` | A function that is asked how each cell looks |

That function gets the value, the key or name of its column, and the number of its row from 0, or `null`
for the names at the top. It answers what `style()` takes for letters, and `align`:

```ghost
import { table } from "ghost:terminal";

const stock = [["Yuzu", 12], ["Citron", 0], ["Pomelo", 3]];

console.log(table(stock, {
    columns: ["Fruit", "Left"],
    style: (value, column, row) => {
        if (row == null) { return { color: "pink", align: "center" }; }
        if (column == "Left" and value == 0) { return { color: "red", bold: true }; }
    },
}));
// ╭────────┬──────╮
// │ Fruit  │ Left │
// ├────────┼──────┤
// │ Yuzu   │   12 │
// │ Citron │    0 │
// │ Pomelo │    3 │
// ╰────────┴──────╯
```

## Lists and trees

```ghost
import { tree, bullets } from "ghost:terminal";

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

`bullets()` also has `marker`, for something else than `•`, and `color` for the markers. A marker
can be a function, which gets the item:

```ghost
import { bullets } from "ghost:terminal";

const isDone = { Yuzu: true, Citron: false, Pomelo: true };

console.log(bullets(isDone.keys(), { marker: (name) => isDone[name] ? "✓" : " " }));
// ✓ Yuzu
//   Citron
// ✓ Pomelo
```

`numbered: "roman"` counts `I`, `II`, `III`.

`tree()` has `color` for its branches, which can be a function that gets what they are below, and
`marks` for other branches:

```ghost
import { tree } from "ghost:terminal";

const marks = { item: "├── ", last: "└── ", down: "│   ", gap: "    " };

console.log(tree({ src: ["main.gs", { towers: ["arrow.gs"] }] }, { marks: marks }));
// src
// ├── main.gs
// └── towers
//     └── arrow.gs
```

## Pictures

`pixels()` takes a list of rows, each a list of colours, and puts two of them above each other in every
letter. `null` is nothing:

```ghost
import { pixels } from "ghost:terminal";

const [o, x] = [null, "red"];

console.log(pixels([
    [o, x, o, x, o],
    [x, x, x, x, x],
    [x, x, x, x, x],
    [o, x, x, x, o],
    [o, o, x, o, o],
]));
```

```text
▄█▄█▄
▀███▀
  ▀
```

Where there is no colour, darker and lighter letters stand for them.

## Charts

```ghost
import { bars, meter, sparkline } from "ghost:terminal";

console.log(bars({ tea: 12, coffee: 30, water: 7.5 }, { width: 30, color: "teal" }));
// tea    ███████▋ 12
// coffee ███████████████████ 30
// water  ████▊ 7.5

console.log("This week:", sparkline([3, 5, 4, 8, 12, 9, 2]));
// This week: ▂▃▂▅█▆▁

console.log(meter(0.4, { width: 25 }));
// ████████░░░░░░░░░░░░░ 40%
```

`meter()` shows a part of a whole, from 0 to 1. Its `color` can be a list, to blend from one to
the next, and `label` is what is written instead of the percentage.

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
import { wrap, strip, style, measure, truncate } from "ghost:terminal";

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

These change when somebody changes the size of the window. Write `terminal.width` and not
`import { width }` in an app: a name that is imported is read once and stays as it was.

`notify("The build is done")` has the desktop show a message, if the terminal can do that.

`examples/terminal/drawing` has the examples of Lip Gloss, written in Ghost.

Questions, progress and whole programs are in [Questions and apps](apps.md), and lists, fields and
tabs in [Parts of apps](parts.md).
