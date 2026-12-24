// The branches below one item can have another colour than the rest.
import { tree } from "ghost:terminal";

console.log(tree({
    Vendors: {
        "Glossier": null,
        "Claire’s Boutique": null,
        "Nyx": ["Lip Gloss", "Foundation"],
        "Mac": null,
        "Milk": null,
    },
}, { color: (above) => if (above == "Nyx") { 212; } else { 99; } }));
