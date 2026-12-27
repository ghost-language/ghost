// The fire of an old game: each spot is a little cooler than the one it came from.
import "ghost:math";
import "ghost:random";
import "ghost:terminal";
import { App, run, pixels } from "ghost:terminal";

const palette = [
    0, 233, 234, 52, 53, 88, 89, 94, 95, 96, 130, 131, 132, 133, 172, 214, 215, 220, 220, 221, 3, 226, 227, 230, 231,
];

class Fire extends App {
    rows = [];
    seconds = 0;

    start() {
        this.light(terminal.width, terminal.height);
        this.every(50, () => this.spread());
        this.every(1000, () => { this.seconds += 1; });
    }

    resize(width, height) { this.light(width, height); }
    key(key) { if (key == "q" or key == "escape") { this.quit(); } }

    // Two spots fit above each other in one letter. The lowest are the hottest.
    private light(width, height) {
        const count = (height - 1) * 2;
        this.rows = (0..<count).map((row) => (0..<width).map(() => if (row == count - 1) { palette.length() - 1; } else { 0; }));
    }

    private spread() {
        for (let y in 1..<this.rows.length()) {
            const [above, here] = [this.rows[y - 1], this.rows[y]];
            const last = here.length() - 1;
            for (let x, heat in here) {
                const wind = random.integer(0, 2);
                const place = math.max(0, math.min(last, x - wind + 1));
                above[place] = math.max(0, heat - wind % 2);
            }
        }
    }

    view() {
        const picture = pixels(this.rows.map((row) => row.map((heat) => palette[heat])));

        return `${picture}\nPress q or ctrl+c to quit. Elapsed: ${this.seconds}s`;
    }
}

await run(new Fire(), { fullScreen: true });
