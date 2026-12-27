// All colours, turning around the middle of the terminal.
import "ghost:terminal";
import { App, run, gradient } from "ghost:terminal";

const colors = [
    "#881177", "#aa3355", "#cc6666", "#ee9944", "#eedd00", "#99dd55",
    "#44dd88", "#22ccbb", "#00bbcc", "#0099cc", "#3366bb", "#663399",
];

class Splash extends App {
    angle = 0;

    start() { this.every(33, () => { this.angle = (this.angle + 3) % 360; }); }
    key(key) { this.quit(); }

    view() {
        const line = "█".repeat(terminal.width);

        return gradient((0..<terminal.height).map(() => line).join("\n"), colors, { angle: this.angle });
    }
}

await run(new Splash(), { fullScreen: true });
