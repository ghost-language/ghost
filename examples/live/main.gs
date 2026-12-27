// A room to talk in: whatever somebody writes is there for all others at once.
// Start it with `ghost main.gs` in this folder, and open the address in two windows.

import { Route, events, listen } from "ghost:http";

const listeners = new Set();
const said = [];

Route.files("/", "public");

Route.get("/", () => (
    <html lang="en">
        <head>
            <meta charset="utf-8" />
            <title>A room</title>
            <link rel="stylesheet" href="/room.css" />
            <script src="/room.js" defer></script>
        </head>
        <body>
            <h1>A room</h1>
            <ul>{said.map((text) => (<li>{text}</li>))}</ul>
            <form>
                <input name="text" placeholder="Say something" autocomplete="off" autofocus />
            </form>
        </body>
    </html>
));

Route.post("/", (request) => {
    const { text = "" } = request.form();
    if (text.trim() == "") { return; }
    said.push(text);
    for (let listener in listeners) { listener.send({ text }, { event: "said" }); }
});

Route.get("/news", () => events(async (out) => {
    listeners.add(out);
    await out.untilClosed();
    listeners.remove(out);
}));

const server = listen(3000);
console.log(`The room is at ${server.url}`);
