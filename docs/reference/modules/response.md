# Response

An answer: of a route, or of another server to `fetch()`. It comes from `ghost:http`.

```ghost
import { Response } from "ghost:http";

const response = new Response({ name: "Frost" }, { status: 201 });
console.log(response.status, response.header("content-type"), response.text());
// 201 application/json {"name":"Frost"}
```

### `new Response(body = null, options?: map)`

An answer with something in it: text, a tag, `Bytes`, a generator, or anything that can be JSON. Options: `status` and
`headers`.

### `static file(path: string): Response`

A file. If there is none, the answer is a 404.

### `status: number`

The number that says how it went: 200 is fine.

### `isOk(): boolean`

Whether the status is from 200 to 299.

### `headers: map`

All headers, with names in small letters. `set-cookie` has a list.

### `header(name: string, value?)`

A header, or with a value sets it and answers the response. `null` takes it away.

### `cookie(name: string, value: string?, options?: map): Response`

Sets a cookie, or with `null` takes it away. Options: `maxAge` in seconds, `expires`, `path`, `domain`, `secure`,
`httpOnly` and `sameSite`. Programs in the page can't read it and other sites can't send it, unless `httpOnly` is
`false` or `sameSite` is `"none"`.

### `text(): string`

The body as text.

### `json()`

The body, read as JSON.

### `bytes(): Bytes`

The body as it is.

### `read(): Promise`

The next text of an answer that comes in pieces, as much as there is by now, and `null` after the last. An
answer is read in pieces if it was asked for with `stream: true`. One that is whole has one piece.

```ghost
import { Route, simulate } from "ghost:http";

Route.get("/lines", () => "one\ntwo");

const response = await simulate("GET", "/lines", { stream: true });
await response.eachLine((line) => console.log(line));
// one
// two
```

### `readBytes(): Promise`

The same as `Bytes`.

### `readLine(): Promise`

The next line without its end, and `null` after the last.

### `eachLine(work: function): Promise`

Calls a function with every line there is to come. The promise is settled after the last.

### `readEvent(): Promise`

The next event that a server sends, as a map with `event`, `data` and `id`, and `null` after the last. `event`
is `"message"` if it has no name, and `data` is text.

### `eachEvent(work: function): Promise`

Calls a function with every event there is to come. The promise is settled after the last.

### `finish(): Promise`

Waits for the rest, and is a promise of the answer with all that nobody has read. Only that has `text()`,
`json()` and `bytes()`.

### `stop()`

Hangs up. What was still to come is lost, and reading is `null`.
