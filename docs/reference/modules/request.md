# Request

What somebody asks a server for. It comes from `ghost:http`, and is the first thing that the function of a route
gets.

```ghost
import { Route, simulate } from "ghost:http";

Route.get("/towers", (request) => request.query.page);

console.log((await simulate("GET", "/towers?page=2")).text()); // 2
```

### `new Request(method: string, url: string, options?: map)`

One made by hand, for a test or for middleware that asks for something else. Options: `headers`, `body`, `form` and
`ip`.

### `method: string`

Such as `GET` or `POST`.

### `path: string`

The path of the address, decoded.

### `url: string`

The whole address.

### `ip: string`

Whom it comes from. Behind another server that is always the other server.

### `query: map`

What stands after the `?` in the address.

### `parameters: map`

The parts of the path that have a name in the route.

### `context: map`

For middleware to leave something for those after it.

### `headers: map`

All headers, with names in small letters.

### `header(name: string)`

A header, or `null`. Capitals make no difference.

### `cookies: map`

All cookies.

### `cookie(name: string)`

A cookie, or `null`.

### `form(): map`

What a form has sent: texts, and an `Upload` for each file.

### `json()`

The body, read as JSON. If it is none, the answer is a 400.

### `text(): string`

The body as text.

### `bytes(): Bytes`

The body as it is.

### `accepts(type: string): boolean`

Whether the other side asks for something of this type, such as `"text/html"`.
