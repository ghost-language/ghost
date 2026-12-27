// Some terminals show how far a program is beside its name, or in the dock.
import "ghost:math";
import { App, run, meter, keyHelp } from "ghost:terminal";

class WindowProgress extends App {
    share = 0.5;
    isKnown = true;

    start() { this.tell(); }

    key(key) {
        switch (key) {
            case "up", "k" { this.share = math.min(1, this.share + 0.1); }
            case "down", "j" { this.share = math.max(0, this.share - 0.1); }
            case "s" { this.isKnown = !this.isKnown; }
            case "q", "escape" { this.quit(); }
        }
        this.tell();
    }

    private tell() { this.window({ progress: if (this.isKnown) { this.share; } else { true; } }); }

    view() {
        const state = if (this.isKnown) { meter(this.share); } else { "It goes on, and nobody knows for how long."; };

        return `The window shows this as well, in iTerm2, Ghostty and others:\n\n${state}\n\n` +
            keyHelp({ "↑/↓": "change", s: "known or not", q: "quit" });
    }
}

await run(new WindowProgress());
