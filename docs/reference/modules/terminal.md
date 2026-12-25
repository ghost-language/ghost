# ghost:terminal

Boxes, tables and colours for programs that write to a terminal, questions, and whole apps.

```ghost
import { box, style, row } from "ghost:terminal";

const strong = style({ bold: true, color: "orange" });
console.log(box(strong("Game over"), { title: "Lumen" }));
```

What draws something answers a string. Options are a map, and all of them can be left out. A color is a name such
as `red`, `gray` or `brightBlue`, or a mix such as `"#ff7eb6"`.

## Text

### `style(options: map): function`

A function that gives a text a look. Options are `color`, `background`, `bold`, `dim`, `italic`,
`underline`, `strike` and `reverse`.

### `gradient(text: string, colors: list): string`

A text that goes from one color to the next.

### `markdown(text: string, options?: map): string`

A text in Markdown as it is meant to look. The option is `width`.

### `code(text: string): string`

A program in color.

### `strip(text: string): string`

A text without its colors.

## Laying out

### `box(content, options?: map): string`

A line around something. Options are `border` (`"rounded"`, `"square"`, `"thick"`, `"double"`, `"ascii"` or
`"none"`), `color`, `background`, `title`, `padding`, `width`, `height` and `align`.

### `row(blocks: list, options?: map): string`

Blocks beside each other. Options are `gap` and `align` (`"top"`, `"center"` or `"bottom"`).

### `column(blocks: list, options?: map): string`

Blocks below each other. Options are `gap` and `align` (`"left"`, `"center"` or `"right"`).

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

### `tree(value: map): string`

A map as branches.

### `bars(amounts: map, options?: map): string`

A bar for each number in a map. Options are `width` and `color`.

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

A class that extends `App` is an app, and `TextField` is one that can be a part of others. Both have a page
of their own.

### `run(app: App, options?: map): Promise`

Runs an app until it ends, and answers what it gave to `quit()`. Options are `fullScreen`, `mouse` and `keep`.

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

## Its size

### `width: number`

How many columns the terminal has.

### `height: number`

How many lines the terminal has.
