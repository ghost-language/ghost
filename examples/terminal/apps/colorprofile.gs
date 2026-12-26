// How many colours the terminal has, and the nearest it can show to one it may not have.
import { App, colors, run, style } from "ghost:terminal";

const magenta = style({ color: "#6b50ff" });

class Profile extends App {
    key(key) { this.quit(); }
    view() { return `This will produce the best matching color: ${magenta("Charming!")}\nColor count: ${colors}\n\nPress any key to quit.`; }
}

await run(new Profile());
