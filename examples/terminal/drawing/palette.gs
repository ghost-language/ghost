// Every colour that has a number, each beside the number it has.
import { row, style } from "ghost:terminal";

function swatches(first, last) {
    const parts = [];
    for (let color in first..last) {
        parts.push(style({ color: color, width: 4, align: "right" })(color));
        parts.push(style({ background: color, width: 6 })(""));
    }
    return row(parts, { gap: 1 });
}

const lines = [];
for (let first in [0, 6, 8, 14]) { lines.push(swatches(first, first + if (first % 8 == 0) { 5; } else { 1; })); }
lines.push("");
for (let step in 0..<36) { lines.push(swatches(16 + step * 6, 21 + step * 6)); }
lines.push("");
for (let step in 0..<4) { lines.push(swatches(232 + step * 6, 237 + step * 6)); }

console.log(lines.join("\n"));
