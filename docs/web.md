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

Several can be asked at the same time: `await Promise.all(urls.map(url => fetch(url)))`.

## Who can reach it

`listen(3000)` listens at `localhost`, which nobody else can reach. `listen(3000, { host: "0.0.0.0" })` is for
everybody. Put a program such as Caddy or nginx before it there, which speaks `https` and passes requests on.

A whole small program with routes, a class that answers and pages is in `examples/web`.
