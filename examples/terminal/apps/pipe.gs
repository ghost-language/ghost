// Takes what another program says and lets somebody change it: `echo hello | ghost pipe.gs`.
import { App, TextField, run } from "ghost:terminal";

const text = console.read();

class Pipe extends App {
    field = new TextField({ text: text ?? "", width: 48 });

    key(key) {
        switch (key) {
            case "enter", "escape" { this.quit(this.field.text); }
            default { this.field.key(key); }
        }
    }

    view() { return `\nYou piped in: ${this.field.view()}\n\nPress ^C to exit`; }
}

await run(new Pipe());
