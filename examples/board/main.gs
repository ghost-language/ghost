// A board that everybody who has it open draws on together.
// Start it with `ghost main.gs` in this folder, and open the address in two windows.

import "ghost:json" as json;
import { Route, listen, socket } from "ghost:http";

const colors = ["#e5484d", "#f76b15", "#30a46c", "#0090ff", "#8e4ec6"];
const people = new Set();
const lines = [];
let count = 0;

Route.files("/", "public");

Route.get("/", () => (
    <html lang="en">
        <head>
            <meta charset="utf-8" />
            <title>A board</title>
            <link rel="stylesheet" href="/board.css" />
            <script src="/board.js" defer></script>
        </head>
        <body>
            <canvas></canvas>
            <p><b></b> here</p>
        </body>
    </html>
));

Route.get("/lines", () => socket(async (person) => {
    const color = colors[count % colors.length()];
    count += 1;
    people.add(person);
    tell({ people: people.length() });
    // Whoever comes later sees what has been drawn.
    person.send({ lines });

    await person.eachMessage((message) => {
        const line = { color, points: json.decode(message) };
        lines.push(line);
        tell({ lines: [line] });
    });

    people.remove(person);
    tell({ people: people.length() });
}));

function tell(news) {
    for (let person in people) { person.send(news); }
}

const server = listen(3000);
console.log(`The board is at ${server.url}`);
