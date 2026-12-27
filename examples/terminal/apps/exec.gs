// Lets another program have the terminal: an editor, until it is closed.
import "ghost:os";
import { App, run } from "ghost:terminal";
import { run as start } from "ghost:process";

class Editing extends App {
    isFull = false;
    problem = null;

    async key(key) {
        switch (key) {
            case "q" { this.quit(); }
            case "a" {
                this.isFull = !this.isFull;
                this.window({ fullScreen: this.isFull });
            }
            case "e" { await this.edit(); }
        }
    }

    async edit() {
        const editor = await start(os.env.EDITOR ?? "vim", [], { terminal: true });
        if (editor.isOk()) { return; }
        this.problem = `it ended with ${editor.code}`;
        this.quit();
    }

    view() {
        if (this.problem != null) { return `Error: ${this.problem}`; }

        return "Press 'e' to open your EDITOR.\nPress 'a' to toggle the altscreen\nPress 'q' to quit.";
    }
}

await run(new Editing());
