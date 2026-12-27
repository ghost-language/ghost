# EventStream

Where a function sends events to a page that listens. `events()` of `ghost:http` gives it one.

```ghost
import { Route, events, simulate } from "ghost:http";

Route.get("/news", () => events(async (out) => {
    await out.send("hello");
    await out.send({ tower: "Frost" }, { event: "built", id: 7 });
}));

const news = await simulate("GET", "/news", { stream: true });
await news.eachEvent((news) => console.log(news.event, news.data));
// message hello
// built {"tower":"Frost"}
```

### `send(data, options?: map): Promise`

Sends an event: a text as it is, and anything else as JSON. The promise is settled once it is on its way, and
is `false` if nobody is there any more. A function that sends on after that, and never asks for `isOpen` or
`untilClosed()`, is stopped.

Options: `event`, its name, `id`, which a browser that comes back sends as `Last-Event-ID`, and `retry`, after
how many milliseconds it should come back.

### `isOpen: boolean`

Whether somebody still listens.

### `untilClosed(): Promise`

Waits until nobody listens any more. Afterwards the function can clean up.
