// A list that changes: things are added, chosen and thrown away, and it says so.
import "ghost:math";
import "ghost:timer";
import "ghost:random";
import "ghost:terminal";
import { App, run, List, style, Spinner, keyHelp } from "ghost:terminal";
import { names, remarks } from "../data/groceries";

const title = style({ color: "#fffdf5", background: "#25a065", padding: [0, 1] });
const status = style({ color: "#04b575" });
const about = style({ color: 243 });
const bright = style({ color: "#ee6ff8" });
const calm = style({ color: "#ad58b4" });

const any = (list) => list[random.integer(0, list.length() - 1)];
const grocery = () => ({ name: any(names), remark: any(remarks) });

class Groceries extends App {
    items = [];
    list;
    said = null;
    count = 0;
    isLoading = false;
    spinner = new Spinner({ kind: "line" });
    isFull = false;
    hasTitle = true;

    constructor() {
        for (let place in 0..<24) { this.items.push(grocery()); }
        this.list = new List(this.items, { height: this.room(), pages: true, draw: (item, isHere) => this.draw(item, isHere) });
    }

    private room() { return math.max(1, math.floor((terminal.height - 10) / 3)); }

    private draw(item, isHere) {
        const [name, remark] = if (isHere) { [bright(item.name), calm(item.remark)]; } else { [item.name, about(item.remark)]; };

        return `${name}\n${remark}\n`;
    }

    // Says something for as long as it takes to read it.
    async say(text) {
        this.said = text;
        this.count += 1;
        const mine = this.count;
        await timer.wait(1000);
        if (mine == this.count) { this.said = null; }
    }

    resize() {
        this.list.height = this.room();
        this.list.go(this.list.at);
    }

    key(key) {
        const item = this.list.item;
        switch (key) {
            case "a" {
                const added = grocery();
                this.items = [added, ...this.items];
                this.list.change(this.items);
                this.say(`Added ${added.name}`);
            }
            case "x", "backspace" {
                if (item == null) { return; }
                this.items = this.items.filter((other) => other != item);
                this.list.change(this.items);
                this.say(`Deleted ${item.name}`);
            }
            case "enter" { if (item != null) { this.say(`You chose ${item.name}`); } }
            case "s" { this.isLoading = !this.isLoading; }
            case "T" { this.hasTitle = !this.hasTitle; }
            case "?" { this.isFull = !this.isFull; }
            case "q", "escape" { this.quit(); }
            default { this.list.key(key); }
        }
    }

    view() {
        const start = if (this.hasTitle) { title("Groceries"); } else { ""; };
        const turning = if (this.isLoading) { `${this.spinner.view()} `; } else { ""; };
        const said = if (this.said == null) { about(`${this.items.length()} items`); } else { status(this.said); };
        const help = keyHelp({
            "↑/↓": "move", enter: "choose", a: "add item", x: "delete", s: "toggle spinner", T: "toggle title", q: "quit", "?": "more",
        }, { full: this.isFull, width: terminal.width - 4 });

        return style({ margin: [1, 2] })(`${turning}${start} ${said}\n\n${this.list.view()}\n\n${help}`);
    }
}

await run(new Groceries(), { fullScreen: true });
