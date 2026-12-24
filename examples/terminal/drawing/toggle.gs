// The same files on a coloured block.
import { style, tree } from "ghost:terminal";

const pink = style({ color: 212 });
const gray = style({ color: 255 });
const folder = (name, isOpen = true) => `${pink(if (isOpen) { "▼"; } else { "▶"; })} ${pink(name)}`;

const drawn = tree({
    folder("~/charm"): {
        folder("ayman", false): null,
        folder("bash"): { folder("tools"): ["zsh", "doom-emacs"].map(gray) },
        folder("carlos"): { folder("emotes"): ["chefkiss.png", "kekw.png"].map(gray) },
        folder("maas", false): null,
    },
}, { color: 212 });

console.log(style({ background: 57, padding: [1, 3], margin: [1, 3], width: 40 })(drawn));
