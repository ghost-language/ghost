# Route

Says what answers which request. It comes from `ghost:http`.

```ghost
import { Route, simulate } from "ghost:http";

Route.get("/towers/{id}", (request, id) => `Tower ${id}`);

console.log((await simulate("GET", "/towers/7")).text()); // Tower 7
```

In a path, `{id}` is any one part, and `{...path}` at its end all that is left. The function gets the
`Request` and then each of these. The same path with the same method again takes the place of the first.

### `static get(path: string, answer: function)`

Answers a browser that asks for a page. `HEAD` requests come here too.

### `static post(path: string, answer: function)`

Answers a form that is sent.

### `static put(path: string, answer: function)`

Answers a `PUT` request, which puts something in the place of what was there.

### `static patch(path: string, answer: function)`

Answers a `PATCH` request, which changes a part of something.

### `static delete(path: string, answer: function)`

Answers a `DELETE` request.

### `static options(path: string, answer: function)`

Answers an `OPTIONS` request. Without one it is told which methods the path has.

### `static group(options: map, routes: function)`

Gives all routes that the function makes the same beginning, middleware or both.

```ghost
import { Route } from "ghost:http";

Route.group({ prefix: "/admin", middleware: [(request, next) => next()] }, () => {
    Route.get("/towers", () => "All of them");
});
```

### `static resource(path: string, controller: class)`

Makes the usual routes to those static methods that the class has: `index`, `create`, `store`, `show`, `edit`,
`update` and `destroy`.

### `static files(path: string, folder: string)`

Answers with the files in a folder, but for those whose name begins with a dot.

### `static middleware(...functions)`

Puts functions around every request. Each gets the request and `next`, and answers itself or with `next()`.

### `static error(answer: function)`

Makes the answer when something went wrong, from the request and the error. If it answers `null`, the usual one is
sent.
