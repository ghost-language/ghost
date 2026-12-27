// How long there is left.
import { App, run, Timer, keyHelp } from "ghost:terminal";

class Countdown extends App {
    timer = new Timer(5000);

    start() {
        this.timer.start();
        this.every(50, () => { if (this.timer.isOver) { this.quit(); } });
    }

    key(key) {
        switch (key) {
            case "s" { this.timer.key(" "); }
            case "r" { this.timer.reset(); }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        if (this.timer.isOver) { return "All done!"; }
        const change = if (this.timer.isGoing) { "stop"; } else { "start"; };

        return `Exiting in ${this.timer.view()}\n\n` + keyHelp({ s: change, r: "reset", q: "quit" });
    }
}

await run(new Countdown());
