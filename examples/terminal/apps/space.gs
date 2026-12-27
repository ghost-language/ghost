// Flies through the dark.
import "ghost:math";
import "ghost:random";
import "ghost:terminal";
import { App, run, style, pixels } from "ghost:terminal";

const strong = style({ bold: true });
const gray = (light) => 232 + math.round(math.max(0, math.min(1, light)) * 23);

class Space extends App {
    rows = [];
    frame = 0;

    start() {
        this.fill(terminal.width, terminal.height);
        this.every(33, () => { this.frame += 1; });
    }

    resize(width, height) { this.fill(width, height); }
    key(key) { if (key == "q" or key == "escape") { this.quit(); } }

    private fill(width, height) {
        const count = (height - 1) * 2;
        this.rows = (0..<count).map((row) => {
            const light = (count - row) / count;

            return (0..<width).map(() => gray(light * light + random.random() * 0.2 - 0.1));
        });
    }

    view() {
        const moved = this.rows.map((row) => {
            const at = this.frame % row.length();

            return [...row.slice(at, row.length()), ...row.slice(0, at)];
        });

        return `${strong("Space")}\n${pixels(moved)}`;
    }
}

await run(new Space(), { fullScreen: true });
