// Counts down and ends by itself.
import { App, run } from "ghost:terminal";

class Countdown extends App {
    left = 5;

    start() {
        this.every(1000, () => {
            this.left -= 1;
            if (this.left == 0) { this.quit(); }
        });
    }

    key(key) { if (key == "q" or key == "escape") { this.quit(); } }

    view() {
        return `Hi. This program will exit in ${this.left} seconds.\n\nTo quit sooner press ctrl-c, or press ctrl-z to suspend...`;
    }
}

await run(new Countdown());
