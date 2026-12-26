// Leaves nothing behind.
import { App, run } from "ghost:terminal";

class Vanish extends App {
    key(key) { this.quit(); }
    view() { return "Press any key to quit.\n(When this program quits, it will vanish without a trace.)"; }
}

await run(new Vanish(), { keep: false });
