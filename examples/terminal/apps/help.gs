// The keys that there are, in a line or in columns.
import { App, keyHelp, row, run, style } from "ghost:terminal";

const chosen = style({ color: "#ff75b7" });

class Help extends App {
    last = null;
    isFull = false;

    key(key) {
        switch (key) {
            case "up", "k" { this.last = "↑"; }
            case "down", "j" { this.last = "↓"; }
            case "left", "h" { this.last = "←"; }
            case "right", "l" { this.last = "→"; }
            case "?" { this.isFull = !this.isFull; }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        const status = if (this.last == null) { "Waiting for input..."; } else { "You chose: " + chosen(this.last); };
        const help = if (this.isFull) {
            row([
                keyHelp({ "↑/k": "move up", "↓/j": "move down", "←/h": "move left", "→/l": "move right" }, { full: true }),
                keyHelp({ "?": "toggle help", q: "quit" }, { full: true }),
            ], { gap: 4 });
        } else {
            keyHelp({ "?": "toggle help", q: "quit" });
        };
        return `\n${status}\n\n\n${help}`;
    }
}

await run(new Help());
