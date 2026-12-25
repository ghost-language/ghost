# ghost:csv

Reads and writes tables with a line for each row, as spreadsheets save them.

```ghost
import "ghost:csv";

const enemies = csv.decode("name,health\nSlime,3\nOgre,40\n");
for (let { name, health } in enemies) {
    console.log(name, health.toNumber());
}
// Slime 3
// Ogre 40
```

### `decode(text: string, options?: map): list`

A map for each row, whose keys are the values of the first row. Every value is a string. All rows need as
many as the first one has; lines with nothing in them are no rows.

`hasHeader: false` makes a list of each row instead, the first one too. `separator` is what stands between
two values, if it is no comma.

```ghost
import "ghost:csv";

console.log(csv.decode("1;2\n3;4", { separator: ";", hasHeader: false })); // [["1", "2"], ["3", "4"]]
```

### `encode(rows: list, options?: map): string`

A table of maps, with their keys as its first line, or of lists. What a map doesn't have stays empty, and so
does `null`. `separator` is what stands between two values, if it is no comma.

```ghost
import "ghost:csv";

const scores = [{ name: "Ada", points: 9 }, { name: "Ben, the 2nd", points: 7 }];
console.log(csv.encode(scores));
// name,points
// Ada,9
// "Ben, the 2nd",7
//
```
