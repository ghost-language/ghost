// Gives the terminal back to the shell for a while. `fg` brings the program back.
import { App, run } from "ghost:terminal";

class Suspend extends App {
    isBack = false;

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "ctrl+z" {
                this.suspend();
                this.isBack = true;
            }
        }
    }

    view() {
        const start = if (this.isBack) { "Welcome back. "; } else { ""; };

        return `\n${start}Press ctrl-z to suspend, ctrl+c to interrupt, q or esc to exit\n`;
    }
}

await run(new Suspend());
