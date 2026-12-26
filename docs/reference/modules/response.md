# Response

An answer: of a route, or of another server to `fetch()`. It comes from `ghost:http`.

```ghost
import { Response } from "ghost:http";

const response = new Response({ name: "Frost" }, { status: 201 });
console.log(response.status, response.header("content-type"), response.text());
// 201 application/json {"name":"Frost"}
```

### `new Response(body = null, options?: map)`

An answer with something in it: text, a tag, `Bytes`, or anything that can be JSON. Options: `status` and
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
