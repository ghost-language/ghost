# ghost:terminal

Boxes, tables and colours for programs that write to a terminal, questions, and whole apps.

```ghost
import { Box, style } from "ghost:terminal";

const Strong = style({ bold: true, color: "orange" });
console.log(<Box title="Lumen"><Strong>Game over</Strong></Box>);
```

Layouts are made of tags. What draws something answers a string. Options are a map, and all of them can be left out. A color is a name such
as `red`, `gray` or `brightBlue`, or a mix such as `"#ff7eb6"`.

## Text

### `style(options: map): function`

A function that gives a text a look, which can also be used as a tag. Options for its letters are `color`, `background`, `bold`, `dim`, `italic`,
`underline`, `strike` and `reverse`. Those for its room are `padding`, `margin`, `border`, `borderColor`, `title`,
`width`, `height`, `align`, `vertical` and `fill`.

### `Text(options: map): string`

Something with a look of its own: `<Text color="red" bold>Stop</Text>`. Attributes are the options of `style()`.

### `gradient(text: string, colors: list, options?: map): string`

A text that goes from one color to the next. The option is `angle`.

### `blend(colors: list, count: number): list`

That many colors, from the first to the last.

### `markdown(text: string, options?: map): string`

A text in Markdown as it is meant to look. The option is `width`.

### `code(text: string): string`

A program in color.

### `strip(text: string): string`

A text without its colors.

## Laying out

### `Box(options: map): string`

A line around something: `<Box title="News">Hello</Box>`. Attributes are the options of `style()`, such as `border`
(`"rounded"`, `"square"`, `"thick"`, `"double"`, `"ascii"` or `"none"`), `title`, `padding`, `width` and `align`.

### `Row(options: map): string`

What is in it beside each other: `<Row gap={2}>…</Row>`. Attributes are `gap` and `align` (`"top"`, `"center"` or
`"bottom"`).

### `Column(options: map): string`

What is in it below each other. Attributes are `gap` and `align` (`"left"`, `"center"` or `"right"`).

### `Overlay(options: map): string`

The first thing in it with the others in front. Attributes are `align`, `vertical`, `column` and `row`.

### `borders: map`

The characters of each border, to make one of your own from.

### `wrap(text: string, width: number): string`

A text in lines that aren't longer than `width`.

### `truncate(text: string, width: number): string`

A text with each line cut to `width`, and `…` where something is missing.

### `measure(text: string): number`

How many columns the widest line of a text takes.

## Lists and charts

### `table(rows: list, options?: map): string`

Rows that are maps or lists. Options are `columns`, `border`, `color`, `lines` and `width`.

### `bullets(items: list, options?: map): string`

A line for each item, with those of a list in it below the one before. Options are `numbered`, `marker` and
`color`.

### `tree(value: map, options?: map): string`

A map as branches. Options are `color` and `marks`.

### `bars(amounts: map, options?: map): string`

A bar for each number in a map. Options are `width` and `color`.

### `meter(share: number, options?: map): string`

A part of a whole, from 0 to 1. Options are `width`, `color` and `label`.

### `pixels(rows: list): string`

A picture, from a list of colors for each row. `null` is nothing.

### `sparkline(numbers: list): string`

How numbers go up and down, on one line.

## Questions

These wait for somebody, so they are `await`ed. Escape leaves a question, and the answer is then `null`, or
`false` from `confirm()`.

### `ask(question: string, options?: map): Promise`

Asks for a text. Options are `default`, `text`, `placeholder`, `secret` and `check`, a function that answers
what is wrong with a text, or `null`.

### `confirm(question: string, options?: map): Promise`

Asks for a yes or a no. The option is `default`, which is what enter answers.

### `choose(question: string, items: list | map, options?: map): Promise`

Lets somebody choose one of some items, or several with `many`. Those of a map are its values, and the answer
is a key. Options are `many` and `height`.

## Taking a while

### `progress(items, title: string = ""): Generator`

Goes through a list or a generator, and shows how far the loop over it has got.

```ghost
import { progress } from "ghost:terminal";

for (let level in progress(["Forest", "Castle"], "Loading")) {
    console.log(level);
}
// Forest
// Castle
```

### `spin(title: string, work): Promise`

Turns a spinner while a function or a promise is at work, and answers what that does.

## Apps

A class that extends `App` is an app. `TextField`, `TextArea`, `List`, `Table`, `Viewport`, `Pages`, `Tabs`,
`FilePicker`, `Spinner`, `Stopwatch`, `Timer` and `Motion` are apps that can be parts of others. Each has a page
of its own.

### `run(app: App, options?: map): Promise`

Runs an app until it ends, and answers what it gave to `quit()`. Options are `fullScreen`, `mouse`,
`title`, `color`, `background`, `progress`, `releases` and `keep`.

### `keyHelp(keys: map, options?: map): string`

Which keys there are and what they do. Options are `full`, for a line for each, and `width`.

### `simulate(app, options?: map)`

Plays the terminal for an app, or for a function that asks questions, so that both can be tested. The answer
has `press()`, `type()`, `paste()`, `click()` and `resize()`, which are `await`ed, and `text`, `answer`,
`isRunning`, `width` and `height`. Options are `width` and `height`.

```ghost
import { confirm, simulate } from "ghost:terminal";

const screen = simulate(() => confirm("Start?"));
await screen.press("y");
console.log(screen.answer); // true
```

## Commands

`Command` says what a program can be told to do where it is started, and has a page of its own.

## The terminal itself

### `isDark: boolean`

Whether its background is dark. One that doesn't say counts as dark.

### `colors: number`

How many colors it has: 16777216, 256, 16 or 0.

### `notify(text: string)`

Has the desktop show a message, if the terminal can do that.

### `width: number`

How many columns the terminal has.

### `height: number`

How many lines the terminal has.
