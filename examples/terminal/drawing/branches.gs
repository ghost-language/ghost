// The marks of a tree can be others.
import { tree } from "ghost:terminal";

console.log(tree({
    ".": {
        macOS: null,
        Linux: ["NixOS", "Arch Linux (btw)", "Void Linux"],
        BSD: ["FreeBSD", "OpenBSD"],
    },
}, {
    marks: { item: "├── ", last: "└── ", down: "│   ", gap: "    " },
}));
