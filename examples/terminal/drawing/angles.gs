// Colours that cross a block at an angle.
import { box, column, gradient, isDark, row, style } from "ghost:terminal";

const gradients = [
    { name: "Sunset Diagonal", colors: ["#ff6b6b", "#ffb74d", "#ffdfba"], angle: 45 },
    { name: "Ocean Wave", colors: ["#0077b6", "#48cae4", "#ade8f4"], angle: 90 },
    { name: "Forest Mist", colors: ["#228b22", "#90ee90", "#ffffe0"], angle: 135 },
    { name: "Purple Dream", colors: ["#9370db", "#dda0dd", "#ffb6c1"], angle: 180 },
    { name: "Fire Gradient", colors: ["#ff0000", "#ffa500", "#ffff00"], angle: 225 },
];

const title = style({ bold: true, color: if (isDark) { "#e2e8f0"; } else { "#2d3748"; } });
const line = if (isDark) { "#a0aec0"; } else { "#718096"; };
const block = "█".repeat(30) + ("\n" + "█".repeat(30)).repeat(9);

const cards = gradients.map((one) => column([
    title(`${one.name} (${one.angle}°)`),
    box(gradient(block, one.colors, { angle: one.angle }), { padding: 0, borderColor: line }),
]));

console.log(row(cards.slice(0, 2), { gap: 2 }));
console.log(row(cards.slice(2, 4), { gap: 2 }));
console.log(cards[4]);
