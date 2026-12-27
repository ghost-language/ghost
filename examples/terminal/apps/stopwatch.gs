// How long something has taken.
import { App, run, keyHelp, Stopwatch } from "ghost:terminal";

class Watch extends App {
    watch = new Stopwatch();

    start() { this.watch.start(); }

    key(key) {
        switch (key) {
            case "s" { if (this.watch.isGoing) { this.watch.stop(); } else { this.watch.start(); } }
            case "r" { this.watch.reset(); }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        const change = if (this.watch.isGoing) { "stop"; } else { "start"; };

        return `Elapsed: ${this.watch.view()}\n\n` + keyHelp({ s: change, r: "reset", q: "quit" });
    }
}

await run(new Watch());
