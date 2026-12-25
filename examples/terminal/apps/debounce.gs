// Ends a second after the last key. Each key starts the wait again.
import { App, run } from "ghost:terminal";
import "ghost:timer";

class Debounce extends App {
    count = 0;

    async key(key) {
        this.count += 1;
        const mine = this.count;
        await timer.wait(1000);
        // Only the last one still has the count that it began with.
        if (mine == this.count) { this.quit(); }
    }

    view() {
        return `Key presses: ${this.count}\nTo exit press any key, then wait for one second without pressing anything.`;
    }
}

await run(new Debounce());
