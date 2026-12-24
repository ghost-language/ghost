// Something turns while somebody waits.
import { App, Spinner, run } from "ghost:terminal";

class Loading extends App {
    spinner = new Spinner({ kind: "dot", color: 205, title: "Loading forever...press q to quit" });

    key(key) { if (key == "q" or key == "escape") { this.quit(); } }
    view() { return `\n\n   ${this.spinner.view()}\n\n`; }
}

await run(new Loading());
