// What `ghost:http` has that is written in Ghost, after `streams.gs`. What it calls besides is in
// `http.rs`.

class HttpError extends Error {
    readonly status;

    constructor(status: number, message: string? = null) {
        super(message ?? titleOf(status));
        this.status = status;
    }
}

function abort(status: number, message: string? = null) {
    throw new HttpError(status, message);
}

// What requests and answers have in common. Rust reads the first two fields.
abstract class Message {
    private content;
    private isFile;
    readonly headers;

    constructor(content, headers, isFile = false) {
        this.content = content;
        this.headers = headers;
        this.isFile = isFile;
    }

    bytes(): Bytes { return bytesOf(this); }
    text(): string { return textOf(this); }
    json() { return decode(this.text()); }
}

class Request extends Message {
    readonly method;
    readonly path;
    readonly url;
    readonly ip;
    parameters = {};
    context = {};
    private known = {};

    constructor(method: string, url: string, options: map = {}) {
        const read = readRequest(method, url, options);
        super(read.body, read.headers);
        this.method = read.method;
        this.path = read.path;
        this.url = read.url;
        this.ip = read.ip;
    }

    get query() { return this.once("query", () => queryOf(this.url)); }
    get cookies() { return this.once("cookies", () => cookiesOf(this.header("cookie") ?? "")); }

    header(name: string) { return this.headers[name.toLowerCase()]; }
    cookie(name: string) { return this.cookies[name]; }

    json() { return understood(() => super.json()); }

    form() {
        const type = this.header("content-type") ?? "";

        return this.once("form", () => understood(() => formOf(this, type, uploaded)));
    }

    accepts(type: string): boolean { return (this.header("accept") ?? "").contains(type); }

    private once(name, find) {
        if (!this.known.has(name)) { this.known[name] = find(); }

        return this.known[name];
    }
}

// What a client has sent that makes no sense is its own mistake.
function understood(read) {
    try {
        return read();
    } catch (error) {
        throw new HttpError(400, error.message);
    }
}

function uploaded(name, content, type) { return new Upload(name, content, type); }

class Upload {
    readonly name;
    readonly type;
    private content;

    constructor(name: string, content, type: string? = null) {
        this.name = name;
        this.content = contentOf(content)[1];
        this.type = type ?? typeOf(name);
    }

    get size() { return this.bytes().length(); }
    bytes(): Bytes { return asBytes(this.content); }
    text(): string { return asText(this.content); }
    save(path: string) { save(path, this.bytes()); }
}

class Response extends Message {
    readonly status;
    private own = null;
    private whole = null;

    constructor(body = null, options: map = {}) {
        const { status, headers } = readAnswer(options);
        if (body is Generator) { body = new Pieces(body); }
        const [type, content] = if (body is WholeFile) {
            [typeOf(body.path), body.path];
        } else if (body is Source) {
            [body.type, body];
        } else if (body is Reader) {
            [null, body];
        } else {
            contentOf(body);
        };
        if (type != null and !headers.has("content-type")) { headers["content-type"] = type; }
        super(content, headers, body is WholeFile);
        this.status = status ?? if (body == null) {
            204;
        } else if (body is Talk) {
            101;
        } else {
            200;
        };
    }

    isOk(): boolean { return this.status >= 200 and this.status < 300; }

    header(name: string, ...value) {
        if (value.length() == 0) { return this.headers[name.toLowerCase()]; }
        setHeader(this.headers, name, value[0]);

        return this;
    }

    cookie(name: string, value: string?, options: map = {}) {
        const line = cookieLine(name, value, options);
        const others = this.headers["set-cookie"] ?? [];
        this.headers["set-cookie"] = others.concat([line]);

        return this;
    }

    async read() { return await this.reader.take("read"); }
    async readBytes() { return await this.reader.take("readBytes"); }
    async readLine() { return await this.reader.take("readLine"); }
    async readEvent() { return await this.reader.take("readEvent"); }

    async eachLine(work: function) {
        let line = await this.readLine();
        while (line != null) {
            await work(line);
            line = await this.readLine();
        }
    }

    async eachEvent(work: function) {
        let event = await this.readEvent();
        while (event != null) {
            await work(event);
            event = await this.readEvent();
        }
    }

    async finish(): Response {
        const reader = sourceOf(this);
        if (!(reader is Reader)) { return this; }
        // Everybody who asks gets the same.
        this.whole = this.whole ?? reader.take("finish");

        return answered(this.status, this.headers, await this.whole);
    }

    stop() {
        const reader = sourceOf(this);
        if (reader is Reader) { reader.leave(); }
    }

    private get reader() {
        const reader = sourceOf(this);
        if (reader is Reader) { return reader; }
        this.own = this.own ?? readable(this.bytes());

        return this.own;
    }

    static file(path: string): Response {
        const found = findFile(path);
        if (found == null) { abort(404); }

        return new Response(new WholeFile(found));
    }
}

// Tells a `Response` that its body is the file with that path.
class WholeFile {
    readonly path;
    constructor(path) { this.path = path; }
}

function redirect(url: string, options: map = {}): Response {
    const { status } = readRedirect(options);

    return new Response(null, { status: status ?? 303 }).header("location", locationOf(url));
}

// What the group around a route adds to it, while its function runs.
let around = { prefix: "", middleware: [], isGroup: false };
let everywhere = [];
let ownError = null;

function add(method, path, answer) { put(method, around.prefix + path, answer, around.middleware); }

class Route {
    static get(path: string, answer: function) { add("GET", path, answer); }
    static post(path: string, answer: function) { add("POST", path, answer); }
    static put(path: string, answer: function) { add("PUT", path, answer); }
    static patch(path: string, answer: function) { add("PATCH", path, answer); }
    static delete(path: string, answer: function) { add("DELETE", path, answer); }
    static options(path: string, answer: function) { add("OPTIONS", path, answer); }

    static group(options: map, routes: function) {
        const { prefix, middleware } = readGroup(options);
        const outer = around;
        around = {
            prefix: outer.prefix + (prefix ?? ""),
            middleware: outer.middleware.concat(middleware ?? []),
            isGroup: true,
        };
        try {
            routes();
        } catch (error) {
            around = outer;
            throw error;
        }
        around = outer;
    }

    static resource(path: string, controller) {
        for (let [method, end, answer] in actionsOf(path, controller)) {
            add(method, path + end, answer);
        }
    }

    static files(path: string, folder: string) {
        const start = if (path.endsWith("/")) { path; } else { path + "/"; };
        add("GET", start + "{...path}", (request, path) => {
            const { found, to } = findFileIn(folder, path, request.url);
            if (to != null) { return redirect(to, { status: 308 }); }
            if (found == null) { abort(404); }

            return new Response(new WholeFile(found));
        });
    }

    static middleware(...given) { everywhere = addMiddleware(everywhere, given, around.isGroup); }

    static error(answer: function) { ownError = answer; }
}

// Requests

// Calls one function around another, each of which may answer or go on with `next()`.
// Whatever goes wrong is an answer to those around it.
async function through(layers, place, request, last) {
    try {
        const answer = await if (place == layers.length()) {
            last(request);
        } else {
            layers[place](request, (changed = request) => through(layers, place + 1, changed, last));
        };
        const response = responseOf(answer);
        const source = sourceOf(response);
        if (source is Source) { await source.prepare(response); }

        return response;
    } catch (error) {
        return await failed(request, error);
    }
}

function responseOf(answer) {
    if (answer is Response) { return answer; }

    return new Response(answer);
}

async function routed(request) {
    const found = find(request.method, request.url);
    if (found.to != null) { return redirect(found.to, { status: 308 }); }
    if (found.allow != null) {
        if (request.method == "OPTIONS") { return new Response().header("allow", found.allow); }
        const refused = await failed(request, new HttpError(405));

        return refused.header("allow", found.allow);
    }
    if (found.answer == null) { abort(found.status); }

    const { answer, middleware, names, values } = found;
    for (let index, name in names) { request.parameters[name] = values[index]; }
    if (middleware.length() == 0) { return await answer(request, ...values); }

    return await through(middleware, 0, request, (request) => answer(request, ...values));
}

async function failed(request, error) {
    const status = if (error is HttpError) { error.status; } else { 500; };
    if (status == 500) { report(error); }
    if (ownError != null) {
        try {
            const answer = await ownError(request, error);
            if (answer is Response) { return answer; }
            if (answer != null) { return new Response(answer, { status }); }
        } catch (another) {
            report(another);
        }
    }
    // What went wrong inside the program is nobody else's business.
    const message = if (status == 500) { titleOf(500); } else { error.message; };
    if (request.accepts("text/html")) {
        return new Response(<Failed status={status} message={message} />, { status });
    }
    if (request.accepts("json")) { return new Response({ error: message }, { status }); }

    return new Response(`${status} ${message}\n`, { status });
}

function Failed({ status, message }) {
    const looks = "
        :root { color-scheme: light dark; }
        body { display: grid; place-content: center; min-height: 90vh; margin: 0; text-align: center;
            font-family: ui-monospace, Menlo, Consolas, monospace; }
        h1 { margin: 0; font-size: 4rem; font-weight: 500; letter-spacing: -0.05em; }
        p { margin: 0.5rem 0; opacity: 0.6; }
    ";

    return (
        <html lang="en">
            <head>
                <meta charset="utf-8" />
                <meta name="viewport" content="width=device-width, initial-scale=1" />
                <title>{status} {message}</title>
                <style>{new Html(looks)}</style>
            </head>
            <body>
                <main><h1>{status}</h1><p>{message}</p></main>
            </body>
        </html>
    );
}

// What Rust calls for each request that arrives.
async function serve(number, method, url, options) {
    const request = new Request(method, url, options);
    const response = await through(everywhere, 0, request, routed);
    const source = sourceOf(response);
    const { status, headers } = response;
    if (source == null) { return send(number, response, status, headers); }
    if (source is Talk) {
        const { refused, protocol } = await greeted(request, source);
        if (refused != null) { return send(number, refused, refused.status, refused.headers); }

        const line = new FarLine(welcome(number, request.headers, headers, protocol));

        return await source.begin(line, protocol);
    }

    const made = if (source is Reader) { new Relay(source); } else { source; };
    if (request.method == "HEAD") {
        made.leave();

        return sendHead(number, status, headers);
    }
    const start = (type) => {
        setType(response, type);

        return new Wire(number, begin(number, status, headers, made.areEvents));
    };
    await pour(made, start, async (error) => {
        const refused = await failed(request, error);
        send(number, refused, refused.status, refused.headers);
    });
}

// Whether a request can have a socket: why not, as an answer, or the protocol of it.
async function greeted(request, source) {
    const [status, text] = greet(request.headers, source.options);
    if (status == null) { return { refused: null, protocol: text }; }
    const refused = await failed(request, new HttpError(status, text));
    if (status == 426) { refused.header("upgrade", "websocket"); }

    return { refused, protocol: null };
}

async function simulate(method: string, url: string, options: map = {}): Response | Socket {
    const [isStream, isSocket] = isWanted(options);
    const { stream: _, socket: __, ...rest } = options;
    const request = new Request(method, url, rest);
    if (isSocket) { askForSocket(request.headers); }
    const response = await through(everywhere, 0, request, routed);
    const source = sourceOf(response);
    if (source is Talk) {
        const { refused, protocol } = await greeted(request, source);
        if (refused != null) { return refused; }
        const [here, there] = NearLine.both();
        source.begin(there, protocol);

        return new Socket(here, protocol);
    }
    if (!(source is Source)) {
        return if (isStream) { response; } else { await response.finish(); };
    }

    const first = new Promise();
    const begin = (type) => {
        setType(response, type);
        const pipe = new Pipe();
        first.resolve(answered(response.status, response.headers, pipe));

        return pipe;
    };
    pour(source, begin, async (error) => first.resolve(await failed(request, error)));
    const answer = await first;

    return if (isStream) { answer; } else { await answer.finish(); };
}

// An answer whose headers say what it is, if anything does.
function answered(status, headers, body) {
    const response = new Response(body, { status, headers });
    if (!headers.has("content-type")) { response.header("content-type", null); }

    return response;
}

class Server {
    readonly host;
    readonly port;
    private number;
    private isSecure;

    constructor(host, port, number, isSecure) {
        this.host = host;
        this.port = port;
        this.number = number;
        this.isSecure = isSecure;
    }

    get url(): string { return urlOf(this.host, this.port, this.isSecure); }
    stop() { return stop(this.number); }
}

function listen(port: number, options: map = {}): Server {
    const [host, given, number, isSecure] = open(port, options);

    return new Server(host, given, number, isSecure);
}

async function fetch(url: string, options: map = {}): Response {
    const [status, headers, body, flow] = await ask(url, options);

    return answered(status, headers, if (flow == null) { body; } else { new Incoming(flow); });
}

const parts = {
    serve, Route, Request, Response, Upload, HttpError, Server,
    abort, redirect, listen, fetch, simulate, stream, events, socket, connect, Stream, EventStream, Socket,
};
