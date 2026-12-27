// Two eyes that look at whoever looks at them, and blink.
import "ghost:math";
import "ghost:timer";
import "ghost:random";
import "ghost:terminal";
import { App, run, style } from "ghost:terminal";

const white = style({ color: "#f0f0f0" });
const [wide, high] = [15, 12];
const apart = 40;
const frames = 20;

class Eyes extends App {
    frame = 0;

    async start() {
        while (this.isRunning) {
            // Once in a while they blink twice.
            await timer.wait(if (random.integer(0, 9) == 0) { 300; } else { random.integer(1000, 4000); });
            for (let frame in 1..frames) {
                this.frame = frame % frames;
                await timer.wait(50);
            }
        }
    }

    key(key) { this.quit(); }

    // How far they are open. They close faster and faster, and open slower and slower.
    private get opening() {
        const part = this.frame / (frames / 2);

        return if (part < 1) { 1 - part * part; } else { (part - 1) * (3 - part); };
    }

    view() {
        const tall = math.max(1, math.floor(high * this.opening));
        const middle = math.floor(terminal.height / 2);
        const left = math.floor((terminal.width - apart) / 2);
        const lines = (0..<terminal.height).map((row) => {
            const far = (row - middle) / tall;
            if (far * far > 1) { return ""; }
            const half = math.floor(wide * math.sqrt(1 - far * far));
            const eye = "●".repeat(2 * half + 1);
            const between = " ".repeat(math.max(0, apart - 2 * half - 1));

            return " ".repeat(math.max(0, left - half)) + eye + between + eye;
        });

        return white(lines.join("\n"));
    }
}

await run(new Eyes(), { fullScreen: true });
