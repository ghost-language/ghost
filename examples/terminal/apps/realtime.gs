// Counts what happens somewhere else, whenever it happens.
import "ghost:timer";
import "ghost:random";
import { App, run, Spinner } from "ghost:terminal";

class Activity extends App {
    spinner = new Spinner({ kind: "dot" });
    count = 0;

    async start() {
        while (this.isRunning) {
            await timer.wait(random.integer(100, 999));
            this.count += 1;
        }
    }

    key(key) { this.quit(); }
    view() { return `\n ${this.spinner.view()} Events received: ${this.count}\n\n Press any key to exit\n`; }
}

await run(new Activity());
