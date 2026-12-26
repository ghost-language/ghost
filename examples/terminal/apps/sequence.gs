// Some things happen one after the other, and some at the same time.
import { App, run } from "ghost:terminal";
import "ghost:timer";

async function say(text, time) {
    await timer.wait(time);
    console.log(text);
}

class Sequence extends App {
    async start() {
        await Promise.all([
            this.inOrder(["A", "B", "C"], 500),
            this.inOrder(["1", "2", "3"], 0),
        ]);
        await say("Z", 0);
        this.quit();
    }

    private async inOrder(names, time) {
        for (let name in names) { await say(name, time); }
    }

    key(key) { this.quit(); }
    view() { return ""; }
}

await run(new Sequence());
