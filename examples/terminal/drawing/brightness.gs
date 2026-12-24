// Lighter and darker steps of a colour, on the way to white and to black.
import { blend, style } from "ghost:terminal";

const colors = { Red: "#ff0000", Blue: "#0066ff", Green: "#00ff00", Gray: "#808080" };
const strong = style({ bold: true });

function steps(color, end) {
    return blend([color, end], 21).slice(1, 21).map((step) => style({ color: step })("██")).join("");
}

for (let name, color in colors) {
    console.log(strong(name));
    console.log(`Lighter: ${steps(color, "#ffffff")}`);
    console.log(`Darker:  ${steps(color, "#000000")}\n`);
}
