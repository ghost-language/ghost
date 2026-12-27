# Server

What `listen()` answers: a server that is open. It comes from `ghost:http`.

```ghost
import { Route, fetch, listen } from "ghost:http";

Route.get("/", () => "Hello");

const server = listen(0);
console.log((await fetch(server.url)).text()); // Hello
await server.stop();
```

### `host: string`

Where it listens.

### `port: number`

The port, which is worth asking for after `listen(0)`.

### `url: string`

The address that it can be reached at from here.

### `stop(): Promise`

Takes no more requests. The promise is settled once everybody has an answer.
