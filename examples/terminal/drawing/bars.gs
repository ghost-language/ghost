// Colours that go from one to the next, along a line.
import { column, gradient, isDark, style } from "ghost:terminal";

const gradients = {
    "Sunset": ["#ff6b6b", "#ffb74d", "#ffdfba"],
    "Ocean": ["#0077b6", "#48cae4", "#ade8f4"],
    "Forest": ["#228b22", "#90ee90", "#ffffe0"],
    "Purple Dream": ["#9370db", "#dda0dd", "#ffb6c1"],
    "Fire": ["#ff0000", "#ffa500", "#ffff00"],
};

const title = style({ bold: true, color: if (isDark) { "#e2e8f0"; } else { "#2d3748"; } });
const name = style({ width: 14, color: if (isDark) { "#cbd5e0"; } else { "#4a5568"; } });

const lines = [title("Color Gradient Examples") + "\n"];
for (let called, colors in gradients) {
    lines.push(name(called) + gradient("█".repeat(50), colors) + "\n");
}
console.log(column(lines));
