# ghost:hex

Turns bytes into two digits each, and back.

```ghost
import "ghost:hex";

console.log(hex.encode(new Bytes([137, 80, 255]))); // 8950ff
console.log(hex.decode("8950ff")[0]);               // 137
```

### `encode(content: string | Bytes): string`

Two digits for each byte, or for each of a text in UTF-8.

### `decode(text: string): Bytes`

The bytes that such digits are of. Their letters may be large or small.
