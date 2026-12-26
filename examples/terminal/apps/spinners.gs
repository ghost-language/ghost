// All that can turn.
import { App, Spinner, run, style } from "ghost:terminal";

const kinds = ["line", "dot", "dots", "jump", "pulse", "points", "globe", "moon", "monkey"];
const text = style({ color: 252 });
const help = style({ color: 241 });

class Spinners extends App {
    at = 0;
    all = kinds.map((kind) => new Spinner({ kind: kind, color: 69 }));

    key(key) {
        switch (key) {
            case "h", "left" { this.at = (this.at + kinds.length() - 1) % kinds.length(); }
            case "l", "right" { this.at = (this.at + 1) % kinds.length(); }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        return `\n ${this.all[this.at].view()} ${text("Spinning...")}\n\n` + help("h/l, ←/→: change spinner • q: exit\n");
    }
}

await run(new Spinners());
