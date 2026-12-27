# Socket

A connection over which both sides send messages when they like. `socket()` of `ghost:http` gives one to its
function, and `connect()` opens one to a server.

```ghost
import { Route, simulate, socket } from "ghost:http";

Route.get("/echo", () => socket(async (client) => {
    await client.eachMessage(async (message) => {
        await client.send(message.toUpperCase());
    });
}));

const server = await simulate("GET", "/echo", { socket: true });
await server.send("hello");
console.log(await server.read()); // HELLO
await server.stop();
```

### `send(message): Promise`

Sends a message: a string or `Bytes` as they are, and anything else as JSON. The promise is settled once it is on
its way, and is `false` if the connection is over. A function that sends on after that, and has never read or asked
for `isOpen` or `untilClosed()`, is stopped.

### `read(): Promise`

Waits for the next message, which is a string or `Bytes`. Once the connection is over it is `null`.

### `eachMessage(work: function): Promise`

Calls a function with each message, one after another, until the connection is over. If the function is `async`, the
next one waits for it.

### `stop(status?: number, reason?: string): Promise`

Ends the connection, and waits until the other side knows. The status is 1000 unless you give one of your own,
from 3000 to 4999.

### `untilClosed(): Promise`

Waits until the connection is over.

### `isOpen: boolean`

Whether the connection is still there.

### `status: number?`

With which status it has ended, or `null` while it is open. 1000 is the usual one, 1001 is a page that was left
or a server that stops, and 1006 a connection that was lost.

### `reason: string?`

What the side that ended it said about that, which is mostly nothing. It is `null` while it is open.

### `protocol: string?`

What both sides have agreed to talk, if they were asked with `protocols`.
