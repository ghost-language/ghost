// Maps and lists make a tree.
import { tree } from "ghost:terminal";

console.log(tree({
    Groceries: {
        Fruits: ["Blood Orange", "Papaya", "Dragonfruit", "Yuzu"],
        Items: ["Cat Food", "Nutella", "Powdered Sugar"],
        Veggies: ["Leek", "Artichoke"],
    },
}, { color: "gray" }));
