# On the web

`ghost:http` answers requests from browsers and other programs, and asks other servers.

```ghost
import { Route, listen } from "ghost:http";

Route.get("/", () => "Hello!");
Route.get("/towers/{id}", (request, id) => (<h1>Tower {id}</h1>));

const server = listen(3000);
console.log(`Look at ${server.url}`);
```

The program goes on until it is stopped with Ctrl-C, or with `server.stop()`. Requests that have begun still get
their answer then.

## Routes

A route is a path and a function that answers. The function gets the request, and then each part of the path that has
a name:

```ghost
import { Route, simulate } from "ghost:http";

Route.get("/games/{game}/towers/{id}", (request, game, id) => `Tower ${id} of ${game}`);
Route.get("/files/{...path}", (request, path) => path);

console.log((await simulate("GET", "/games/siege/towers/7")).text()); // Tower 7 of siege
console.log((await simulate("GET", "/files/a/b.txt")).text());        // a/b.txt
```

`simulate()` answers a request without a network. It is how routes are tried in a test.

There are `Route.get`, `post`, `put`, `patch`, `delete` and `options`. Which one is written first doesn't matter: a
path without names goes before one with them. `/towers/` leads on to `/towers`, so each page has one address.

In a program that grows, the routes stand in a file of their own, and classes answer:

```ghost
// routes/web.gs
import { Route } from "ghost:http";
import { Home } from "../controllers/home";
import { Towers } from "../controllers/towers";

Route.get("/", Home.index);
Route.resource("/towers", Towers);
Route.files("/assets", "public");
```

`Route.resource` makes the usual routes to those of these static methods that a class has:

| Method | Request |
|---|---|
| `index(request)` | `GET /towers` |
| `create(request)` | `GET /towers/create` |
| `store(request)` | `POST /towers` |
| `show(request, id)` | `GET /towers/{id}` |
| `edit(request, id)` | `GET /towers/{id}/edit` |
| `update(request, id)` | `PUT` and `PATCH /towers/{id}` |
| `destroy(request, id)` | `DELETE /towers/{id}` |

`Route.files` answers with the files in a folder. Those whose name begins with a dot stay hidden, and nothing leads
out of the folder.

## What can be an answer

| Answer | Sent as |
|---|---|
| A tag | A page, see [Pages of HTML](html.md) |
| Text | Text |
| A map, a list, a number, `true` | JSON |
| An instance with a method `toJson()` | JSON of what that answers |
| `Bytes` | Bytes |
| `null` | Nothing, with the status 204 |
| A generator | Its values one after the other, see [In pieces](#in-pieces) |
| A `Response` | What it says |

A `Response` is for a status, a header or a cookie:

```ghost
import { Response, redirect } from "ghost:http";

const response = new Response("Made", { status: 201 })
    .header("X-Tower", 7)
    .cookie("theme", "dark", { maxAge: 31_536_000 });

console.log(response.status, response.headers["set-cookie"]);
// 201 ["theme=dark; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax"]

console.log(redirect("/towers").header("location")); // /towers
```

A function that answers can be `async`. While it waits, others are answered.

## What a request says

```ghost
import { Route, redirect, simulate } from "ghost:http";

Route.post("/towers", (request) => {
    const { name, level = "1" } = request.form();

    return `${name}, level ${level}`;
});

Route.get("/towers", (request) => {
    const { page = "1" } = request.query;

    return `Page ${page}, in ${request.header("accept-language") ?? "any language"}`;
});

console.log((await simulate("POST", "/towers", { form: { name: "Frost" } })).text()); // Frost, level 1
console.log((await simulate("GET", "/towers?page=2")).text());                        // Page 2, in any language
```

What comes from a query or a form is text. A name that is there more than once has a list, and one that ends in `[]`
always has: `tags[]` is `query.tags`.

- `request.json()` reads JSON, and `request.text()` and `request.bytes()` whatever it is.
- `request.cookie("theme")` is a cookie.
- A file in a form is an `Upload`: `const { photo } = request.form(); photo.save("photos/1.png");`. Choose the name
  yourself, because `photo.name` is only what the other side says.

A form or JSON that makes no sense is answered with the status 400. A body may have 16 megabytes, or what
`listen(3000, { maxBody: … })` says.

## Before and after

Middleware stands around routes. It can answer by itself, or go on with `next()` and do something with the answer:

```ghost
import { Route, abort, simulate } from "ghost:http";

function signedIn(request, next) {
    if (request.header("authorization") != "Bearer secret") { abort(401); }
    request.context.user = "Ada";

    return next();
}

async function timed(request, next) {
    const response = await next();

    return response.header("X-Server", "Ghost");
}

Route.middleware(timed);

Route.group({ prefix: "/admin", middleware: signedIn }, () => {
    Route.get("/", (request) => `Hello ${request.context.user}`);
});

const refused = await simulate("GET", "/admin");
console.log(refused.status, refused.header("x-server")); // 401 Ghost

const answer = await simulate("GET", "/admin", { headers: { Authorization: "Bearer secret" } });
console.log(answer.text()); // Hello Ada
```

`Route.middleware` is for every request, and a group for the routes in it. What one leaves in `request.context` the
others find there.

## When something goes wrong

`abort(404)` ends a request with a status, and `abort(404, "There is no such tower.")` with words of your own. An
error in your program is reported where the server runs, and whoever asked only sees `500 Internal Server Error`. The
server goes on.

`Route.error` makes the page for all of these:

```ghost
import { Route, abort, simulate } from "ghost:http";

Route.get("/towers/{id}", () => abort(404, "There is no such tower."));
Route.error((request, error) => (<h1>{error.message}</h1>));

const answer = await simulate("GET", "/towers/9");
console.log(answer.status, answer.text()); // 404 <h1>There is no such tower.</h1>
```

## In pieces

An answer doesn't have to be there all at once. That of a generator is sent while it is made, so a long table begins
to show at once, and never has to fit into memory:

```ghost
import { Route, simulate } from "ghost:http";

function rows() {
    yield (<h1>Towers</h1>);
    for (let level in 1..3) {
        yield (<p>Level {level}</p>);
    }
}

Route.get("/rows", rows);

console.log((await simulate("GET", "/rows")).text());
// <h1>Towers</h1><p>Level 1</p><p>Level 2</p><p>Level 3</p>
```

Its values are texts, tags and `Bytes`, and promises of these, which are waited for. If the first is a tag it is a page,
and text in it is safe, as it is in a tag.

`stream()` does the same with a function that writes, which can wait for something in between:

```ghost
import { Route, simulate, stream } from "ghost:http";
import { wait } from "ghost:timer";

Route.get("/countdown", () => stream(async (out) => {
    for (let number in [3, 2, 1]) {
        await out.write(`${number}… `);
        await wait(10);
    }
    await out.write("Go!");
}));

console.log((await simulate("GET", "/countdown")).text()); // 3… 2… 1… Go!
```

Wait for `write()`: it takes as long as the other side needs to read. It answers `false` once nobody is there any more.
A function that writes on after that is stopped, so an endless loop does no harm.

`events()` keeps a page up to date. In the browser, `new EventSource("/news")` listens, and connects again by itself:

```ghost
import { Route, events } from "ghost:http";

const listeners = new Set();

Route.get("/news", () => events(async (out) => {
    listeners.add(out);
    await out.untilClosed();
    listeners.remove(out);
}));

Route.post("/news", (request) => {
    for (let listener in listeners) { listener.send(request.json(), { event: "news" }); }
});
```

`untilClosed()` waits until the page is gone, which is the moment to clean up. `out.isOpen` says whether it is.

An error before the first piece is answered as always. After that the status is sent, so all that is left is to hang
up in the middle, which the other side notices.

## Sockets

Where both sides have something to say, `socket()` keeps a connection open for messages in both directions. This is a
room in which everybody hears everybody:

```ghost
import { Route, socket } from "ghost:http";

const people = new Set();

Route.get("/room", () => socket(async (person) => {
    people.add(person);
    await person.eachMessage((message) => {
        for (let other in people) { other.send(message); }
    });
    people.remove(person);
}));
```

`eachMessage()` goes on until the person has left, so what comes after it cleans up. `read()` waits for a single message
and is `null` at the end. A message is a string or `Bytes`, and `send()` makes JSON of everything else. In the browser the
other side is `new WebSocket("/room")`, and in Ghost it is `connect()`:

```ghost
import { Route, connect, listen, socket } from "ghost:http";

Route.get("/greet", () => socket(async (client) => {
    await client.send(`Hello, ${await client.read()}!`);
}));

const server = listen(0);
const greeter = await connect(server.url + "/greet");
await greeter.send("Ada");
console.log(await greeter.read()); // Hello, Ada!
await server.stop();
```

A route for a socket is one like others: middleware goes around it, and `abort(401)` before `socket()` refuses it.
Browsers let any page connect to any server, with the cookies of whoever looks at it. So a page from somewhere else
gets a 403, unless `socket(work, { origins: ["https://example.com"] })` lets it in.

`examples/board` is a board on which everybody draws together.

## Asking other servers

`fetch()` gets something from another server, and is a promise of a `Response`:

```ghost
import { fetch } from "ghost:http";

const response = await fetch("https://api.github.com/repos/ghost-language/ghost");
if (response.isOk()) {
    console.log(response.json().description);
}
```

A status such as 404 is an answer as well, so look at `isOk()`. It fails if there is no answer at all.

| Option | |
|---|---|
| `method: "PUT"` | `"GET"`, or `"POST"` if there is a body |
| `query: { page: 2 }` | Put behind the address |
| `body: { name: "Frost" }` | A map or list is sent as JSON, text and bytes as they are |
| `form: { name: "Frost" }` | What a form in a browser would send, with files as `Upload` |
| `headers: { Authorization: … }` | |
| `timeout: 5000` | How many milliseconds nothing may come, 30 seconds usually |
| `follow: false` | Answers with a redirect and doesn't go where it leads |
| `stream: true` | Answers before all of it is there |

Several can be asked at the same time: `await Promise.all(urls.map(url => fetch(url)))`.

With `stream: true` an answer is read as it comes, with `read()`, `readLine()` or `eachEvent()`. That is how
language models, for one, tell what they are writing:

```ghost
import { fetch } from "ghost:http";

const answer = await fetch("https://example.com/news", { stream: true });
await answer.eachEvent((news) => console.log(news.event, news.data));
```

`await answer.finish()` waits for the rest instead, and `answer.stop()` hangs up. Such an answer can also be what a
route answers: `Route.get("/news", () => fetch(url, { stream: true }))` passes it on piece by piece.

## Who can reach it

`listen(3000)` listens at `localhost`, which nobody else can reach. `listen(3000, { host: "0.0.0.0" })` is for
everybody.

There it should be asked for `https`, and for `wss` where it has sockets. All that takes is a certificate:

```ghost
import { listen } from "ghost:http";

listen(443, { host: "0.0.0.0", certificate: "fullchain.pem", key: "privkey.pem" });
```

These are the files that Let's Encrypt gives out. Once they are renewed the server takes the new ones within a minute,
and nothing has to be started again. A program such as Caddy or nginx before it can do this as well. It speaks HTTP/2
with the browser besides, and passes requests on to a `listen(3000)` that nobody else can reach.

Text is sent packed, with gzip, to every browser that can unpack it, so a page is a third or a quarter as long on its
way. `listen(3000, { compress: false })` leaves that to a program in front.

A whole small program with routes, a class that answers and pages is in `examples/web`, and a room to talk in, which
is all events, in `examples/live`.
