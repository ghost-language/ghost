import "ghost:file";
import "ghost:os";
import { Response, Route, connect, events, fetch, listen, socket, stream } from "ghost:http";

const long = "Ghost ".repeat(200000);
file.write("big.bin", long);

Route.get("/", (request) => request.url.split("//").first());
Route.get("/long", () => long.toBytes());
Route.get("/packed", () => long);
Route.get("/file", () => Response.file("big.bin"));
Route.post("/size", (request) => request.bytes().length());
Route.get("/pieces", () => stream(async (out) => { for (let i in 1..3) { await out.write(`${i} `); } }));
Route.get("/talk", () => socket(async (client) => { await client.eachMessage((message) => client.send(message)); }));

const left = new Promise();
Route.get("/news", () => events(async (out) => {
    await out.send("hello");
    await out.untilClosed();
    left.resolve("left");
}));

const safe = { certificate: "certificate.pem", key: "key.pem" };
const server = listen(0, safe);
console.log(server.url.split(":").first(), (await fetch(server.url)).text());
for (let path in ["/long", "/packed", "/file"]) {
    console.log(path, (await fetch(server.url + path)).text() == long);
}
console.log((await fetch(server.url + "/size", { body: long.toBytes() })).text() == long.length().toString());
console.log((await fetch(server.url + "/pieces")).text());

const line = await connect(server.url.replace("https", "wss") + "/talk");
// Both sides send and read at once.
for (let i in 1..20) { line.send(long); }
let same = 0;
for (let i in 1..20) { if (await line.read() == long) { same += 1; } }
console.log(same);
await line.stop();
console.log(line.status);

const news = await fetch(server.url + "/news", { stream: true });
console.log((await news.readEvent()).data);
news.stop();
console.log(await left);

const plain = await fetch(server.url.replace("https", "http"));
console.log(plain.status, plain.text().trim());
try {
    await fetch(server.url.replace("localhost", "127.0.0.1"));
} catch (error) {
    console.log(error.message.split(": ").last());
}
await server.stop();

function attempt(options) {
    try { listen(0, options); } catch (error) { console.log(`${error.kind}: ${error.message}`); }
}
attempt({ certificate: "certificate.pem" });
attempt({ certificate: 5, key: "key.pem" });
attempt({ certificate: "nothing.pem", key: "key.pem" });
attempt({ certificate: "key.pem", key: "key.pem" });
attempt({ certificate: "certificate.pem", key: "certificate.pem" });
attempt({ certificate: "authority.pem", key: "key.pem" });
