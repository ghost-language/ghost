// Colours along a line that is as long as the terminal is wide.
import "ghost:terminal";
import { App, run, style, isDark, gradient } from "ghost:terminal";

const gradients = {
    "Sunset": ["#ff6b6b", "#ffb74d", "#ffdfba"],
    "Ocean": ["#0077b6", "#48cae4", "#ade8f4"],
    "Forest": ["#228b22", "#90ee90", "#ffffe0"],
    "Purple Dream": ["#9370db", "#dda0dd", "#ffb6c1"],
    "Fire": ["#ff0000", "#ffa500", "#ffff00"],
};

const title = style({ bold: true, color: if (isDark) { "#e2e8f0"; } else { "#2d3748"; } });
const name = style({ bold: true, width: 13, color: if (isDark) { "#cbd5e0"; } else { "#4a5568"; } });
const info = style({ italic: true, color: if (isDark) { "#a0aec0"; } else { "#718096"; } });

class Bars extends App {
    key(key) { if (key == "q" or key == "escape") { this.quit(); } }

    view() {
        const lines = [];
        for (let called, colors in gradients) { lines.push(name(called) + gradient("█".repeat(terminal.width - 13), colors)); }

        return `${title("Color Gradient Examples")}\n\n${lines.join("\n")}\n\n${info("Press Q to exit")}`;
    }
}

await run(new Bars(), { fullScreen: true });
