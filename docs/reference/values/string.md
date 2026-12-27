# string

Text. Write it between `"` or `'`, or between backticks to put values into it.

```ghost
const name = "Ada";
console.log(`Hello, ${name}!`);      // Hello, Ada!
console.log(name[0], name.length()); // A 3
```

A string never changes: each of these methods answers a new one. Positions count letters from 0,
whatever language they are of. A position that isn't there answers an empty string.

`for (let letter in name)` goes through its letters, and `for (let index, letter in name)` through
their positions as well.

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

### `indexOf(part: string | Pattern): number`

Where a text or a pattern is for the first time, or -1 if it isn't there.

```ghost
console.log("banana".indexOf("an")); // 1
console.log("banana".indexOf("x"));  // -1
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

### `split(separator: string | Pattern): list`

Its parts between a separator, which can be a pattern. An empty one gives a list of its letters.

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

### `replace(from: string | Pattern, to: string | function): string`

With another text in every place where one was. A function gets what was found, and then what each group
of a pattern matched, and answers what comes in its place.

```ghost
console.log("a-b-c".replace("-", " ")); // a b c

const number = new Pattern("[0-9]+");
console.log("2 swords, 3 bows".replace(number, (it) => it.toNumber() * 2)); // 4 swords, 6 bows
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

A pattern is a regular expression, such as `[0-9]+` for one digit or more. Each of these takes how it is
written, or a `Pattern`.

### `matches(pattern: string | Pattern): boolean`

Whether a pattern fits somewhere in it.

### `find(pattern: string | Pattern): string`

The first part that fits a pattern, or an empty string.

### `findAll(pattern: string | Pattern): list`

Every part that fits a pattern.

```ghost
console.log("3 swords, 12 coins".findAll("[0-9]+")); // ["3", "12"]
```

### `groups(pattern: string | Pattern)`

What each group matched in the first part that fits, or `null` if none does. It is a list, or a map if the
groups have names. A group that took no part is `null`.

```ghost
const [hours, minutes] = "Open until 18:30".groups("([0-9]+):([0-9]+)");
console.log(hours, minutes); // 18 30
```

### `allGroups(pattern: string | Pattern): list`

The same for every part that fits.

```ghost
for (let { key, value } in "a=1 b=2".allGroups("(?<key>[a-z])=(?<value>[0-9])")) {
    console.log(key, value);
}
// a 1
// b 2
```

## Turning into something else

### `toBytes(): Bytes`

The bytes that it is made of in UTF-8.

### `toNumber(): number`

The number that is written in it. It is an error if there is none.

```ghost
console.log("42".toNumber() + 1); // 43
```

### `toString(): string`

Itself.
