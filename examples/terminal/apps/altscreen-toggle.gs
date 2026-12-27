// Goes back and forth between some lines and the whole terminal.
import { App, run, style } from "ghost:terminal";

const keyword = style({ color: 204, background: 235 });
const help = style({ color: 241 });

class Toggle extends App {
    isFull = false;

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "ctrl+z" { this.suspend(); }
            case " " {
                this.isFull = !this.isFull;
                this.window({ fullScreen: this.isFull });
            }
        }
    }

    view() {
        const mode = if (this.isFull) { " full screen mode "; } else { " inline mode "; };

        return `\n\n  You're in ${keyword(mode)}\n\n\n` + help("  space: switch modes • ctrl-z: suspend • q: exit");
    }
}

await run(new Toggle());
