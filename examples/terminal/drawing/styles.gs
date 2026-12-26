// What a terminal can do, in the middle of a page that is filled with something else.
import { colors, isDark, style } from "ghost:terminal";
import "ghost:terminal";

const marks = [
    style({ bold: true })("bold"),
    style({ dim: true })("dim"),
    style({ italic: true })("italic"),
    style({ underline: true })("underline"),
    style({ strike: true })("strike"),
];
const names = {
    red: "#e88388", green: "#a8cc8c", yellow: "#dbab79", blue: "#71bef2", magenta: "#d290e4",
    cyan: "#66c2cd", gray: "#b9bfca",
};

const letters = [];
const swatches = [];
for (let name, color in names) {
    letters.push(style({ color: color })(name));
    swatches.push(style({ background: color, color: "black" })(name));
}

const words = [
    "",
    `Colors: ${colors}`,
    marks.join(" "),
    letters.join(" "),
    swatches.join(" "),
    "",
    `${style({ bold: true })("Has dark background?")} ${if (isDark) { "Yep."; } else { "Nope!"; }}`,
    "",
].join("\n");

console.log(style({
    width: terminal.width,
    align: "center",
    fill: "/",
    fillColor: if (isDark) { 236; } else { 250; },
})(words));
