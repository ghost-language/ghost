// Gives the window a name. It has its own again afterwards.
import { App, run } from "ghost:terminal";

class Title extends App {
    key(key) { this.quit(); }
    view() { return "\nPress any key to quit."; }
}

await run(new Title(), { title: "Ghost Example" });
