# Pattern

A regular expression: what a piece of text has to look like.

```ghost
const digits = new Pattern("\\d+");
console.log("room 12, floor 3".findAll(digits)); // ["12", "3"]
```

It needs no import. The methods of a string take one: `matches()`, `find()`, `findAll()`, `indexOf()`,
`groups()`, `allGroups()`, `replace()` and `split()`.

What stands in round brackets is a group, and `groups()` answers what each of them matched. A name makes
that easier to read:

```ghost
const day = new Pattern("(?<year>\\d{4})-(?<month>\\d\\d)");
const { year, month } = "Released 2024-05-01".groups(day);
console.log(year, month); // 2024 05
```

A `\` is written twice, because it has a meaning in a string, too. `(?i)` in front lets capitals make no
difference. No pattern takes long, whatever the text: there is none that hangs a program.

| Written | Matches |
| --- | --- |
| `.` | any character |
| `\\d`, `\\w`, `\\s` | a digit, a letter of a name, a space |
| `[abc]`, `[a-z]`, `[^a-z]` | one of these, and one that is none of these |
| `x*`, `x+`, `x?`, `x{2,3}` | any number of them, at least one, one or none, two or three |
| `^`, `$`, `\\b` | the start, the end, the edge of a word |
| `a\|b` | one or the other |

### `new Pattern(text: string)`

A pattern from how it is written. Something wrong in it is reported here.

### `toString(): string`

How it is written.
