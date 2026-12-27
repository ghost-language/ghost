# Stream

Where a function writes an answer that is sent while it is made. `stream()` of `ghost:http` gives it one.

```ghost
import { Route, simulate, stream } from "ghost:http";

Route.get("/report", () => stream(async (out) => {
    await out.write("name,level\n");
    await out.write("Frost,3\n");
}, { headers: { "Content-Type": "text/csv" } }));

console.log((await simulate("GET", "/report")).text().trim());
// name,level
// Frost,3
```

### `write(content): Promise`

Sends a text, a tag or `Bytes`. If the first is a tag it is a page, and text in it is safe. The promise is settled once it is on its way, so waiting for it keeps a fast
program from getting ahead of a slow reader. It is `false` if nobody is there any more. A function that writes
on after that, and never asks for `isOpen` or `untilClosed()`, is stopped.

### `isOpen: boolean`

Whether somebody still reads.

### `untilClosed(): Promise`

Waits until nobody reads any more. Afterwards the function can clean up.
