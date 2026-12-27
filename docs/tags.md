# Tags

What nests deeply is easier to read as tags, as on a web page. They are part of the language:

```ghost
import { Box, Row, Text } from "ghost:terminal";

const player = { name: "Ada", lives: 3 };

console.log(
    <Row gap={1} align="center">
        <Box title="Player">
            <Text bold>{player.name}</Text>
            {player.lives} lives
        </Box>
        is next.
    </Row>
);
// ╭─ Player ─╮
// │ Ada      │ is next.
// │ 3 lives  │
// ╰──────────╯
```

## A tag is a call

A tag calls the function it names. The function gets one map: the attributes, and as `children` a list of
what is between the tag and its end. What it returns is what the tag is.

```ghost
function Card({ title, stars = 0, children }) {
    return `[${title} ${"*".repeat(stars)}] ${children.join(" + ")}`;
}

console.log(<Card title="Frost" stars={3}>slows {"enemies"} down</Card>);
// [Frost ***] slows enemies down

console.log(Card({ title: "Frost", stars: 3, children: ["slows enemies down"] }));
// [Frost ***] slows enemies down
```

So there is nothing to declare. The parameters say what a tag takes, with their defaults, and a tag without
children leaves `children` out: `<Card title="Frost" />`.

A name that a function doesn't take is an error, which says what was probably meant. A function that
passes on whatever it gets takes the rest by name:

```ghost
import { Box } from "ghost:terminal";

function Panel({ children, ...look }) {
    return (
        <Box border="double" {...look}>{children}</Box>
    );
}

console.log(<Panel title="News">Ghost has tags.</Panel>);
// ╔═ News ══════════╗
// ║ Ghost has tags. ║
// ╚═════════════════╝
```

## Attributes

| Written | |
|---|---|
| `gap={2}` | Any value |
| `title="News"` | A text |
| `isOpen` | `true` |
| `{...look}` | All that a map has. If a name comes twice, the later one counts |

Any word can be the name of one, `class` and `for` too, and so can names with a `-`, such as `data-id`.

## What is between tags

Text is written as it is, without quotes. A `{` begins a value, and may hold any expression:

```ghost
import { Column } from "ghost:terminal";

const towers = [
    { name: "Arrow", cost: 100 },
    { name: "Frost", cost: 250 },
];
const gold = 120;

console.log(
    <Column>
        You have {gold} gold, and don't need more.
        {if (gold < 200) { "Save up!" }}
        {towers.map(tower => `${tower.name}: ${tower.cost}`)}
    </Column>
);
// You have 120 gold, and don't need more.
// Save up!
// Arrow: 100
// Frost: 250
```

- `null` is nothing, so `if` without `else` shows something or nothing.
- The items of a list are children by themselves.
- Text over several lines is one text, with a space where each line ends. To have two of them below each other,
  give one a tag of its own, or write it as a value: `{"Save up!"}`.
- What touches is one thing: `{gold} gold` is one text. Two tags beside each other are two things, and so is
  what stands on a line of its own.
- `{"{"}` is a brace, and `{" "}` a blank at the end of a line.
- A remark goes into braces too: `{/* like this */}`.

`<>` and `</>` put a few things together without a tag around them, which gives a list:

```ghost
function rows(names) {
    return names.map(name => (
        <>
            {name}
            {name.length()}
        </>
    ));
}

console.log(rows(["Ada", "Casper"]));
// [["Ada", 3], ["Casper", 6]]
```

## Brackets

A tag that is returned stands in brackets, so it begins on a line of its own and one can see where it ends:

```ghost
import { Row } from "ghost:terminal";

function Score({ name, points }) {
    return (
        <Row gap={1}>
            {name}
            {points}
        </Row>
    );
}

console.log(<Score name="Ada" points={12} />);
// Ada 12
```

`return` always needs them. After `=>` a tag that fits on its line doesn't.

## Values that stay

A tag calls its function each time. What has to remember something, such as a list that knows which item is
chosen, is made once and put in as a value:

```ghost
import { App, List, Column, simulate } from "ghost:terminal";

class Menu extends App {
    list = new List(["Play", "Quit"]);

    key(key) { this.list.key(key); }

    view() {
        return (
            <Column>
                What now?
                {this.list}
            </Column>
        );
    }
}

const screen = simulate(new Menu());
await screen.press("down");
console.log(screen);
// What now?
//   Play
// › Quit
```

The tags of the terminal are in [In the terminal](terminal.md). Those with a small letter make web pages:
[Pages of HTML](html.md).
