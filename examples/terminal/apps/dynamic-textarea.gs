// It grows with what is written in it.
import { App, run, TextArea } from "ghost:terminal";

class Growing extends App {
    area = new TextArea({ placeholder: "Schnrr...", numbers: true, width: 60, height: 3, grow: 15 });

    key(key) { this.area.key(key); }
    paste(text) { this.area.paste(text); }

    view() {
        const area = this.area.view();
        const lines = this.area.text.split("\n").length();

        return `\n${area}\n\nHeight: ${this.area.height} · Lines: ${lines} · Cursor: (${this.area.row}, ${this.area.column})\n\n(ctrl+c to quit)`;
    }
}

await run(new Growing());
