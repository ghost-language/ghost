// A tree of files as an editor shows it, with one of them chosen.
import { style, tree } from "ghost:terminal";

const folder = (name, isOpen = true) => `${if (isOpen) { "▼"; } else { "▶"; }} ${name}`;
const chosen = "kekw.png";

const drawn = tree({
    folder("~/charm"): {
        folder("ayman", false): null,
        folder("bash"): ["doom-emacs"],
        folder("carlos"): { folder("emotes"): ["chefkiss.png", chosen] },
        folder("maas", false): null,
    },
}, { color: 238, marks: { item: "│ ", last: "│ ", down: "│ ", gap: "│ " } });

const line = style({ width: 30, padding: [0, 1] });
const bright = style({ width: 30, padding: [0, 1], background: 57, color: 212, bold: true });
const lines = drawn.split("\n").map((text) => if (text.contains(chosen)) { bright(text); } else { line(text); });

console.log(style({ margin: [1, 2], padding: [1, 0] })(lines.join("\n")));
