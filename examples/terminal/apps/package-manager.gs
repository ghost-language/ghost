// Installs a lot, says what is done, and shows how much there is to do. It is only played.
import "ghost:math";
import "ghost:timer";
import "ghost:random";
import "ghost:terminal";
import { App, run, meter, style, Spinner } from "ghost:terminal";
import { packages } from "../data/packages";

const name = style({ color: 211 });
const done = style({ color: 42 });

const all = packages.map((name) => {
    const number = () => random.integer(0, 9);

    return `${name}-${number()}.${number()}.${number()}`;
});

class Installer extends App {
    spinner = new Spinner({ color: 63 });
    count = 0;

    async start() {
        for (let one in all) {
            await timer.wait(random.integer(50, 249));
            console.log(`${done("✓")} ${one}`);
            this.count += 1;
        }
        this.quit();
    }

    key(key) { if (key == "q" or key == "escape") { this.quit(); } }

    view() {
        const total = all.length();
        if (this.count == total) { return `\n  Done! Installed ${total} packages.\n`; }
        const start = `${this.spinner.view()} Installing ${name(all[this.count])}`;
        const count = `${`${this.count}`.padStart(`${total}`.length(), " ")}/${total}`;
        const bar = meter(this.count / total, { width: 40, color: ["#5a56e0", "#ee6ff8"], label: "" });
        const room = math.max(0, math.min(terminal.width, 90) - 40 - count.length() - 2);

        return style({ width: room })(start) + ` ${bar} ${count}`;
    }
}

await run(new Installer());
