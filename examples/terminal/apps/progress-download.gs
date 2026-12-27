// A file comes in, and the bar follows. There is no network here, so it is only played.
import "ghost:math";
import "ghost:timer";
import "ghost:random";
import { App, run, meter, style } from "ghost:terminal";

const help = style({ color: "#626262" });
const size = 48000000;

class Download extends App {
    loaded = 0;

    async start() {
        while (this.loaded < size) {
            await timer.wait(40);
            this.loaded = math.min(size, this.loaded + random.integer(0, 2000000));
        }
        await timer.wait(750);
        this.quit();
    }

    key(key) { this.quit(); }

    view() {
        const bar = meter(this.loaded / size, { width: 60, color: ["#5a56e0", "#ee6ff8"] });

        return `\n  ${bar}\n\n  ${help("Press any key to quit")}`;
    }
}

await run(new Download());
