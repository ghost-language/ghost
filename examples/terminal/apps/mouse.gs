// Says what the mouse does.
import { App, run } from "ghost:terminal";

class Mouse extends App {
    mouse(event) {
        const what = [event.button, event.action].filter((part) => part != null).join(" ");
        console.log(`(X: ${event.column}, Y: ${event.row}) ${what}`);
    }

    key(key) { if (key == "q" or key == "escape") { this.quit(); } }
    view() { return "Do mouse stuff. When you're done press q to quit.\n"; }
}

await run(new Mouse(), { mouse: true });
