# string

Text. Write it between `"` or `'`, or between backticks to put values into it.

```ghost
const name = "Ada";
console.log(`Hello, ${name}!`); // Hello, Ada!
console.log(name[0], name.length()); // A 3
```

A string never changes: each of these methods answers a new one. Positions count letters from 0,
whatever language they are of. A position that isn't there answers an empty string.

## Asking

### `length(): number`

How many letters it has.

### `isEmpty(): boolean`

Whether it has no letters.

### `contains(part: string): boolean`

Whether a text is somewhere in it.

### `startsWith(part: string): boolean`

Whether it begins with a text.

### `endsWith(part: string): boolean`

Whether it ends with a text.

### `indexOf(part: string): number`

Where a text is for the first time, or -1 if it isn't there.

```ghost
console.log("banana".indexOf("an")); // 1
console.log("banana".indexOf("x")); // -1
```

### `lastIndexOf(part: string): number`

Where a text is for the last time, or -1 if it isn't there.

## Taking parts

### `charAt(index: number): string`

The letter at a position, or an empty string if there is none.

### `slice(start: number, end: number = length()): string`

The part from `start` up to `end`, without the letter at `end`. Both have to be in the text.

```ghost
console.log("sword.png".slice(0, 5)); // sword
```

### `split(separator: string): list`

Its parts between a separator. An empty one gives a list of its letters.

```ghost
console.log("a,b,c".split(",")); // ["a", "b", "c"]
```

### `trim(): string`

Without the blanks and line ends around it.

### `trimStart(): string`

Without the blanks before it.

### `trimEnd(): string`

Without the blanks after it.

## Changing

### `replace(from: string, to: string): string`

With another text in every place where one was.

```ghost
console.log("a-b-c".replace("-", " ")); // a b c
```

### `toUpperCase(): string`

In capitals.

### `toLowerCase(): string`

In small letters.

### `repeat(count: number): string`

Itself several times.

### `padStart(length: number, pad: string = " "): string`

Made as long as `length` by something in front of it. One that is long enough stays as it is.

```ghost
console.log("7".padStart(3, "0")); // 007
```

### `padEnd(length: number, pad: string = " "): string`

Made as long as `length` by something after it.

### `reverse(): string`

With its letters in the other order.

### `format(...values): string`

With a value in place of each `%s`. `%%` is a `%`. A text between backticks usually reads better.

```ghost
console.log("%s has %s coins".format("Ada", 12)); // Ada has 12 coins
```

## Patterns

A pattern is a regular expression, such as `[0-9]+` for one digit or more.

### `matches(pattern: string): boolean`

Whether a pattern fits somewhere in it.

### `find(pattern: string): string`

The first part that fits a pattern, or an empty string.

### `findAll(pattern: string): list`

Every part that fits a pattern.

```ghost
console.log("3 swords, 12 coins".findAll("[0-9]+")); // ["3", "12"]
```

## Turning into something else

### `toNumber(): number`

The number that is written in it. It is an error if there is none.

```ghost
console.log("42".toNumber() + 1); // 43
```

### `toString(): string`

Itself.
