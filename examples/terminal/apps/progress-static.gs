// A bar that is drawn anew each second.
import "ghost:math";
import { App, run, meter, style } from "ghost:terminal";

const help = style({ color: "#626262" });

class Progress extends App {
    share = 0;

    start() {
        this.every(1000, () => {
            if (this.share >= 1) { return this.quit(); }
            this.share = math.min(1, this.share + 0.25);
        });
    }

    key(key) { this.quit(); }

    view() {
        const bar = meter(this.share, { width: 76, color: ["#ff7ccb", "#fdff8c"] });

        return `\n  ${bar}\n\n  ${help("Press any key to quit")}`;
    }
}

await run(new Progress());
