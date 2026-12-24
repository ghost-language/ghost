// Pictures in front of each other, whose borders go through several colours.
import { box, isDark, overlay, style } from "ghost:terminal";

const [near, far, ink] = if (isDark) { ["#3a3943", "#201f26", "#fffaf1"]; } else { ["#858392", "#bfbcc8", "#4d4c57"]; };

function card(text) {
    return box(text, {
        borderColor: ["#ff388b", "#6b50ff", "#12c78f", "#6b50ff", "#eb4268"],
        color: ink,
        width: 16,
        height: 9,
        align: "center",
        vertical: "center",
    });
}

const paint = (color) => style({ color: color });
const slashes = ("/".repeat(43) + "\n").repeat(16) + "/".repeat(43);

let picture = overlay(paint(far)(slashes), paint(near)(slashes), { column: 5, row: 2 });
picture = overlay(picture, card("Bitter Melon"), { column: 22, row: 1 });
picture = overlay(picture, card("Sriracha"), { column: 11, row: 7 });
picture = overlay(picture, card("Pickles"), { column: 4, row: 2 });
console.log(picture);
