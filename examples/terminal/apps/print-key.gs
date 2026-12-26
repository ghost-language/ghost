// Says what every key is called.
import { App, run } from "ghost:terminal";

class PrintKey extends App {
    key(key) { console.log(`You pressed: ${key}`); }
    paste(text) { console.log(`You pasted: ${text}`); }
    view() { return "Press any key to see its name. Press ctrl+c to quit."; }
}

await run(new PrintKey());
