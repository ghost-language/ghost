// What is in a table can have styles of its own.
import { style, table } from "ghost:terminal";

const gray = style({ color: 240 });

console.log(table([
    ["Bubble Tea", gray("Milky")],
    ["Milk Tea", gray("Also milky")],
    ["Actual milk", gray("Milky as well")],
]));
