// A look that has a background goes behind all of a tree, its branches as well.
import { style, tree } from "ghost:terminal";

const item = style({ color: "#ecfe65", bold: true });
const contents = {
    item("# Table of Contents"): {
        item("## Chapter 1"): ["Chapter 1.1", "Chapter 1.2"].map(item),
        item("## Chapter 2"): ["Chapter 2.1", "Chapter 2.2"].map(item),
    },
};

console.log(style({ background: "#1c1c1c", padding: [0, 1] })(tree(contents)));
