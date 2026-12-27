// Has the desktop show a message. Whether it does is up to the terminal.
import { App, run, notify } from "ghost:terminal";

class Notify extends App {
    hasFocus = true;

    focused(isFocused) { this.hasFocus = isFocused; }

    key(key) {
        switch (key) {
            case "enter", " " { notify("Hello from Ghost!"); }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        const state = if (this.hasFocus) { "Many terminals only show it while their window is in the background."; } else { "Now it should be seen."; };

        return `Press enter to send a notification, q to quit.\n\n${state}`;
    }
}

await run(new Notify());
