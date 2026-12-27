# ghost:base64

Turns bytes into letters that go through anything, and back.

```ghost
import "ghost:base64";

const text = base64.encode("Hi, Ada!");
console.log(text);                         // SGksIEFkYSE=
console.log(base64.decode(text).toText()); // Hi, Ada!
```

It hides nothing: anyone can turn it back.

### `encode(content: string | Bytes): string`

Bytes in base64, or those of a text in UTF-8.

### `encodeForURL(content: string | Bytes): string`

The same with letters that have no meaning in an address or in the name of a file.

### `decode(text: string): Bytes`

The bytes that some base64 is of, whichever of the two wrote it. It is an error if it is no base64.
