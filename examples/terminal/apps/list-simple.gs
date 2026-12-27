// A few things, one of which can be had.
import { App, run, List, style, keyHelp } from "ghost:terminal";

const meals = [
    "Ramen", "Tomato Soup", "Hamburgers", "Cheeseburgers", "Currywurst", "Okonomiyaki", "Pasta",
    "Fillet Mignon", "Caviar", "Just Wine",
];
const bright = style({ color: 170 });

class Dinner extends App {
    list = new List(meals, {
        height: 7,
        pages: true,
        draw: (name, isHere) => {
            const line = `${meals.indexOf(name) + 1}. ${name}`;

            return if (isHere) { bright(line); } else { line; };
        },
    });

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "enter" { this.quit(this.list.item); }
            default { this.list.key(key); }
        }
    }

    view() {
        return `What do you want for dinner?\n\n${this.list.view()}\n\n` +
            keyHelp({ "↑/↓": "move", "←/→": "page", enter: "choose", q: "quit" });
    }
}

const meal = await run(new Dinner());
console.log(if (meal == null) { "Not hungry? That’s cool."; } else { `${meal}? Sounds good to me.`; });
