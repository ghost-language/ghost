// Knows whether its window is the one that has the keyboard.
import { App, run } from "ghost:terminal";

class Focus extends App {
    hasFocus = true;
    isTold = true;

    focused(isFocused) { this.hasFocus = isFocused; }

    key(key) {
        switch (key) {
            case "t" { this.isTold = !this.isTold; }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        const state = if (!this.isTold) {
            "disabled";
        } else if (this.hasFocus) {
            "enabled\n\nThis program is currently focused!";
        } else {
            "enabled\n\nThis program is currently blurred!";
        };

        return `Hi. Focus report is currently ${state}\n\nTo quit sooner press ctrl-c, or t to toggle focus reporting...`;
    }
}

await run(new Focus());
