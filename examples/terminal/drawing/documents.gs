// A mark can be as high as the item that it is beside.
import { style, bullets } from "ghost:terminal";

const documents = [
    { name: "Foo Document", time: "2 minutes ago" },
    { name: "Bar Document", time: "10 minutes ago" },
    { name: "Baz Document", time: "20 minutes ago" },
    { name: "Qux Document", time: "1 hour ago" },
];
const chosen = 1;

const bright = style({ color: "#ee6ff8" });
const calm = style({ color: 250 });
const faint = style({ dim: true });

const items = documents.map((document, place) => {
    const paint = if (place == chosen) { bright; } else { calm; };

    return paint(`${document.name}\n${faint(document.time)}\n`);
});

console.log("");
console.log(bullets(items, {
    marker: (item) => if (item == items[chosen]) { bright("│\n│"); } else { " "; },
}));
