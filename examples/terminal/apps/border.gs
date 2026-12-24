// Colours that run around a border.
import { App, box, run } from "ghost:terminal";

const colors = ["#00fa68", "#9900ff", "#ed5353", "#9900ff", "#00fa68"];

class Border extends App {
    turn = 0;

    start() { this.every(66, () => { this.turn = (this.turn + 0.033) % 1; }); }
    key(key) { if (key == "q" or key == "escape") { this.quit(); } }
    view() { return box("Hello, world!", { width: 60, height: 15, borderColor: colors, borderTurn: this.turn }); }
}

await run(new Border(), { fullScreen: true });
