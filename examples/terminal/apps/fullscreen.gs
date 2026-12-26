// The same with the whole terminal for itself, and nothing left behind.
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
    view() { return `\n\n     Hi. This program will exit in ${this.left} seconds...`; }
}

await run(new Countdown(), { fullScreen: true });
