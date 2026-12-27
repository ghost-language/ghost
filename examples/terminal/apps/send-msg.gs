// Results come in from somewhere else while the app runs, and the last five are seen.
import "ghost:math";
import "ghost:timer";
import "ghost:random";
import { App, run, style, Spinner } from "ghost:terminal";

const food = [
    "an apple", "a pear", "a gherkin", "a party gherkin", "a kohlrabi", "some spaghetti", "tacos",
    "a currywurst", "some curry", "a sandwich", "some peanut butter", "some cashews", "some ramen",
];
const quiet = style({ color: 239 });
const help = style({ color: 241 });

class Meals extends App {
    spinner = new Spinner({ color: 63 });
    eaten = [];
    isOver = false;

    async start() {
        while (this.isRunning) {
            const pause = random.integer(100, 899);
            await timer.wait(pause);
            this.eaten.push({ what: food[random.integer(0, food.length() - 1)], time: pause });
        }
    }

    key(key) {
        this.isOver = true;
        this.quit();
    }

    view() {
        const top = if (this.isOver) { "That's all for today!"; } else { `${this.spinner.view()} Eating food...`; };
        const lines = [];
        const missing = math.max(0, 5 - this.eaten.length());
        for (let place in 0..<missing) { lines.push(quiet(".".repeat(30))); }
        for (let meal in this.eaten.slice(math.max(0, this.eaten.length() - 5), this.eaten.length())) {
            lines.push(`🍔 Ate ${meal.what} ${quiet(`${meal.time}ms`)}`);
        }
        const end = if (this.isOver) { ""; } else { help("\n\nPress any key to exit"); };

        return `\n${top}\n\n${lines.join("\n")}${end}`;
    }
}

await run(new Meals());
