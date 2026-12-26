// The size of the terminal, now and whenever it changes.
import { App, run } from "ghost:terminal";
import "ghost:terminal";

class WindowSize extends App {
    key(key) {
        if (key == "q" or key == "escape") { return this.quit(); }
        console.log(`The size of the terminal is ${terminal.width}x${terminal.height}`);
    }

    resize(width, height) { console.log(`It is ${width}x${height} now`); }
    view() { return "When you're done press q to quit.\nPress any other key to query the window-size.\n"; }
}

await run(new WindowSize());
