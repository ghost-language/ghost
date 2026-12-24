// Two apps inside of another, one of which has the keys.
import { App, Spinner, Timer, row, run, style } from "ghost:terminal";

const kinds = ["line", "dot", "dots", "jump", "pulse", "points", "globe", "moon", "monkey"];
const help = style({ color: 241 });

function pane(text, isFocused) {
    return style({
        width: 17,
        height: 7,
        align: "center",
        vertical: "center",
        border: if (isFocused) { "square"; } else { { top: " ", right: " ", bottom: " ", left: " " }; },
        borderColor: 69,
    })(text);
}

class Both extends App {
    timer = new Timer(60000);
    spinner = new Spinner({ kind: kinds[0], color: 69 });
    kind = 0;
    isTimer = true;

    start() { this.timer.start(); }

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "tab" { this.isTimer = !this.isTimer; }
            case "n" {
                if (this.isTimer) {
                    this.timer = new Timer(60000);
                    this.timer.start();
                } else {
                    this.kind = (this.kind + 1) % kinds.length();
                    this.spinner = new Spinner({ kind: kinds[this.kind], color: 69 });
                }
            }
        }
    }

    view() {
        const name = if (this.isTimer) { "timer"; } else { "spinner"; };
        const panes = row([pane(this.timer.view(), this.isTimer), pane(this.spinner.view(), !this.isTimer)]);
        return `${panes}\n${help(`tab: focus next • n: new ${name} • q: exit`)}`;
    }
}

await run(new Both());
