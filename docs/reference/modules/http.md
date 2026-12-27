# ghost:http

Answers requests from browsers, and asks other servers.

```ghost
import { Route, listen } from "ghost:http";

Route.get("/hello/{name}", (request, name) => (<h1>Hello {name}</h1>));

listen(3000);
```

[On the web](../../web.md) shows how it all goes together. `Route`, `Request`, `Response`, `Upload`,
`HttpError`, `Server`, `Stream` and `EventStream` have pages of their own.

### `listen(port: number, options?: map): Server`

Begins to answer requests, and goes on until the program is stopped. Port `0` is any that is free, and
`server.port` says which.

Options: `host`, which is `"localhost"`, `maxBody`, how many bytes a request may bring, and `compress: false` to
send every answer as it is.

### `stream(work: function, options?: map): Response`

An answer that is sent while it is made. The function gets a `Stream` to write to, and the answer ends with
it. Options: `status` and `headers`.

```ghost
import { Route, simulate, stream } from "ghost:http";

Route.get("/count", () => stream(async (out) => {
    for (let number in 1..3) { await out.write(`${number} `); }
}));

console.log((await simulate("GET", "/count")).text().trim()); // 1 2 3
```

### `events(work: function, options?: map): Response`

An answer that stays open, so that a page hears of what happens. The function gets an `EventStream`. Options:
`status` and `headers`.

### `redirect(url: string, options?: map): Response`

An answer that sends the browser on to another address. `{ status: 301 }` says that it is so for good.

### `abort(status: number, message?: string)`

Ends the request with this status, from 400 to 599. It throws an `HttpError`.

### `fetch(url: string, options?: map): Promise`

Asks a server, and is a promise of the `Response`. Any status is an answer; it fails if there is none.

Options: `method`, `headers`, `query`, `body`, `form`, `timeout` in milliseconds, `follow: false` to stay
where a redirect leads on, and `stream: true` to get the answer before all of it is there. Then its
`read()`, `readLine()` and `readEvent()` wait for what comes.

### `simulate(method: string, url: string, options?: map): Promise`

Answers a request as the server would, without a network, for tests. The options are those of `new Request()`,
and `stream: true` as in `fetch()`.

```ghost
import { Route, simulate } from "ghost:http";

Route.get("/", () => "Hello");

const response = await simulate("GET", "/");
console.log(response.status, response.text()); // 200 Hello
```
