# ghost:terminal

Boxes, tables and colours for programs that write to a terminal.

```ghost
import { box, style, row } from "ghost:terminal";

const strong = style({ bold: true, color: "orange" });
console.log(box(strong("Game over"), { title: "Lumen" }));
```

Each of these answers a string. Options are a map, and all of them can be left out. A color is a name such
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

## Its size

### `width: number`

How many columns the terminal has.

### `height: number`

How many lines the terminal has.
