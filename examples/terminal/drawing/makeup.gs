// The branches of a tree have a colour, and so can everything on it.
import { style, tree } from "ghost:terminal";

const root = style({ color: 35 });
const pink = style({ color: 212 });

console.log(tree({
    root("⁜ Makeup"): {
        pink("Glossier"): null,
        pink("Fenty Beauty"): ["Gloss Bomb Universal Lip Luminizer", "Hot Cheeks Velour Blushlighter"].map(pink),
        pink("Nyx"): null,
        pink("Mac"): null,
        pink("Milk"): null,
    },
}, { color: 63 }));
