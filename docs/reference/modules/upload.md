# Upload

A file in a form. It comes from `ghost:http`.

```ghost
import { Request, Upload } from "ghost:http";

const request = new Request("POST", "/", { form: { notes: new Upload("notes.txt", "Buy tea.") } });
const { notes } = request.form();
console.log(notes.name, notes.size, notes.text()); // notes.txt 8 Buy tea.
```

### `new Upload(name: string, content, type?: string)`

One to send with `fetch()` or to try a route with. The content is text or `Bytes`.

### `name: string`

What the other side calls it. Don't save it under that name: anybody can write anything there.

### `type: string`

What the other side says it is, such as `image/png`.

### `size: number`

How many bytes it has.

### `bytes(): Bytes`

What is in it.

### `text(): string`

What is in it, as text.

### `save(path: string)`

Writes it to a file.
