// The cursor of the terminal, in every shape it has.
import { App, run, style } from "ghost:terminal";

const shapes = ["block", "underline", "bar"];

class Cursors extends App {
    at = 0;
    blinks = true;

    key(key) {
        switch (key) {
            case "h", "left" { this.at = (this.at + 2) % 3; }
            case "l", "right" { this.at = (this.at + 1) % 3; }
            case " " { this.blinks = !this.blinks; }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        const shape = shapes[this.at];
        const state = if (this.blinks) { "blinking"; } else { "steady"; };
        const cursor = style({ cursor: shape, blink: this.blinks });

        return `Press left/right to change the cursor style, space to toggle blinking, q or esc to quit.\n\n  <- This is the cursor (a ${state} ${shape})`
            .replace("  <-", `${cursor(" ")} <-`);
    }
}

await run(new Cursors());
