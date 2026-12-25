# ghost:http

Answers requests from a browser.

```ghost
import "ghost:http";

http.handle("/hello", (request) => {
    console.log("Hello from Ghost");
});

http.listen(8080, () => console.log("http://localhost:8080/hello"));
```

### `handle(path: string, answer: function)`

Calls a function for requests to a path. What it writes with `console` is the answer. It gets a map with
`method`, `host`, `body`, `contentLength`, `protocol`, `protocolMajor` and `protocolMinor`. It can be
`async`, and others are answered while it waits.

### `listen(port: number, ready?: function)`

Begins to answer, and goes on until the program is ended. `ready` is called once it has begun.
