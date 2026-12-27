// Things with something to say about each, on several pages.
import "ghost:math";
import "ghost:terminal";
import { App, run, List, style, keyHelp } from "ghost:terminal";
import { things } from "../data/things";

const title = style({ background: 62, color: 230, padding: [0, 1] });
const name = style({ color: 252 });
const about = style({ color: 243 });
const bright = style({ color: "#ee6ff8" });
const calm = style({ color: "#ad58b4" });

function draw(thing, isHere) {
    const paint = if (isHere) { [bright, calm]; } else { [name, about]; };

    return `${paint[0](thing.name)}\n${paint[1](thing.about)}\n`;
}

class Things extends App {
    list = new List(things, { height: this.room(), pages: true, draw: draw });

    // Each has three lines, and there is something above and below them.
    private room() { return math.max(1, math.floor((terminal.height - 9) / 3)); }

    resize() {
        this.list.height = this.room();
        this.list.go(this.list.at);
    }

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            default { this.list.key(key); }
        }
    }

    view() {
        const help = keyHelp({ "↑/↓": "move", "←/→": "page", q: "quit" });
        const count = about(`  ${things.length()} items`);

        return style({ margin: [1, 2] })(`${title("My Fave Things")}\n\n${count}\n\n${this.list.view()}\n\n${help}`);
    }
}

await run(new Things(), { fullScreen: true });
