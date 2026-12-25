// A list of things to do, to be used in a terminal: ghost examples/tasks.gs

import "ghost:math";
import { App, TextField, box, column, confirm, row, run, style } from "ghost:terminal";

const title = style({ color: "pink", bold: true });
const quiet = style({ dim: true });
const done = style({ dim: true, strike: true });
const here = style({ color: "pink" });

class Task {
    isDone = false;

    constructor(public name) {}

    toString() {
        return if (this.isDone) { `◉ ${done(this.name)}`; } else { `◯ ${this.name}`; };
    }
}

class Tasks extends App {
    tasks = [new Task("Try the arrow keys"), new Task("Write something and press enter")];
    at = 0;
    field = new TextField({ placeholder: "something new" });

    get left() {
        return this.tasks.filter((task) => !task.isDone).length();
    }

    async key(key) {
        const last = this.tasks.length() - 1;
        switch (key) {
            case "up" { this.at = math.max(0, this.at - 1); }
            case "down" { this.at = math.min(last, this.at + 1); }
            case "tab" { if (last >= 0) { this.tasks[this.at].isDone = !this.tasks[this.at].isDone; } }
            case "enter" { this.add(); }
            case "escape" { await this.leave(); }
            default { this.field.key(key); }
        }
    }

    paste(text) {
        this.field.paste(text);
    }

    add() {
        if (this.field.text.trim() == "") { return; }
        this.tasks.push(new Task(this.field.text.trim()));
        this.at = this.tasks.length() - 1;
        this.field.change("");
    }

    async leave() {
        if (this.left == 0 or await confirm(`${this.left} left to do. Leave?`)) {
            this.quit(this.left);
        }
    }

    view() {
        const lines = this.tasks.map((task, place) => {
            return row([if (place == this.at) { here("›"); } else { " "; }, task], { gap: 1 });
        });
        return column([
            box(column([...lines, "", `${here("+")} ${this.field.view()}`]), { title: title("Tasks"), width: 40 }),
            quiet("  tab: done   enter: add   escape: leave"),
        ]);
    }
}

const left = await run(new Tasks());

console.log(if (left == 0) { "All done!"; } else { `${left} left for tomorrow.`; });
