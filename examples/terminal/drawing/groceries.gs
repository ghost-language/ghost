// What has been bought is ticked and struck out.
import { bullets, isDark, style } from "ghost:terminal";

const bought = ["Barley", "Cashew Milk", "Fish Cake", "Leeks", "Papaya"];
const groceries = [
    "Artichoke", "Baking Flour", "Bananas", "Barley", "Bean Sprouts", "Cashew Apple", "Cashew Milk",
    "Coconut Milk", "Cucumber", "Fish Cake", "Ginger", "Leeks", "Papaya", "Peach", "Pear", "Quince",
];

const done = style({ strike: true, color: if (isDark) { "#696969"; } else { "#969b86"; } });
const tick = style({ color: if (isDark) { "#73f59f"; } else { "#43bf6d"; } });

console.log(bullets(groceries.map((name) => if (bought.contains(name)) { done(name); } else { name; }), {
    marker: (name) => if (bought.some((other) => name == done(other))) { tick("✓"); } else { "•"; },
}));
