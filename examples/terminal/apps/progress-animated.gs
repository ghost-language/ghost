// The same, but it swings to where it goes.
import "ghost:math";
import { App, run, meter, style, Motion } from "ghost:terminal";

const help = style({ color: "#626262" });

class Progress extends App {
    share = new Motion(0, { time: 900, ease: "spring" });

    start() {
        this.every(1000, () => {
            if (this.share.goal >= 1) { return this.quit(); }
            this.share.to(this.share.goal + 0.25);
        });
    }

    key(key) { this.quit(); }

    view() {
        const share = math.max(0, math.min(1, this.share.value));
        const bar = meter(share, { width: 76, color: ["#5a56e0", "#ee6ff8"] });

        return `\n  ${bar}\n\n  ${help("Press any key to quit")}`;
    }
}

await run(new Progress());
