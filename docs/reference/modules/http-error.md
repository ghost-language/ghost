# HttpError

An error that says with which status a request ends. `abort()` throws one. It comes from `ghost:http`.

```ghost
import { HttpError, abort } from "ghost:http";

try {
    abort(404, "There is no such tower.");
} catch (error) {
    console.log(error is HttpError, error.status, error.message); // true 404 There is no such tower.
}
```

It is an `Error`, so it has everything that one has.

### `new HttpError(status: number, message?: string)`

One with a status from 400 to 599. The message is seen by whoever asked.

### `status: number`

The status.
