import { bars, box, bullets, column, gradient, row, sparkline, style, table } from "ghost:terminal";

const dim = style({ dim: true });
const good = style({ color: "green", bold: true });
const bad = style({ color: "red", bold: true });

const towers = [
    { name: "Arrow", cost: 100, range: 3, state: good("ready") },
    { name: "Frost", cost: 250, range: 2.5, state: good("ready") },
    { name: "Cannon", cost: 400, range: 4, state: bad("broken") },
];

const waves = [4, 9, 7, 14, 12, 21, 18, 30];

const title = gradient("T O W E R   D E F E N S E", ["pink", "purple", "teal"]);
const kills = bars({ Arrow: 42, Frost: 17, Cannon: 8 }, { width: 30, color: "purple" });
const next = bullets(["repair the cannon", "build a wall", ["stone, not wood"]]);

console.log(column([
    title,
    dim(`${towers.length()} towers, wave ${waves.length()}`),
    table(towers),
    row([
        box(kills, { title: "Kills" }),
        box(column([sparkline(waves), dim("per wave")]), { title: "Enemies" }),
    ], { gap: 1 }),
    box(next, { title: "To do", borderColor: "teal" }),
], { gap: 1 }));
