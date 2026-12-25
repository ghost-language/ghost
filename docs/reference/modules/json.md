# ghost:json

Turns lists and maps into text, and back.

```ghost
import "ghost:json";

const text = json.encode({ level: 3, items: ["rope"] });
console.log(text); // {"level":3,"items":["rope"]}
console.log(json.decode(text).level); // 3
```

### `encode(value: list | map): string`

A list or a map as JSON, with everything in it.

### `decode(text: string): list | map`

The list or map that some JSON is of. It is an error if it is no JSON.
