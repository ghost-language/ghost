# ghost:json

Turns lists and maps into text, and back.

```ghost
import "ghost:json";

const text = json.encode({ level: 3, items: ["rope"] });
console.log(text);                    // {"level":3,"items":["rope"]}
console.log(json.decode(text).level); // 3
```

### `encode(value: list | map, options?: map): string`

A list or a map as JSON, with everything in it. `indent` puts each value on a line of its own, with so many
spaces in front, for a file that people read.

```ghost
import "ghost:json";

console.log(json.encode({ level: 3 }, { indent: 4 }));
// {
//     "level": 3
// }
```

### `decode(text: string): list | map`

The list or map that some JSON is of. It is an error if it is no JSON.
