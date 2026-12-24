// A long table to go through.
import { App, Table, keyHelp, run } from "ghost:terminal";
import { cities } from "../data/cities";

class Cities extends App {
    table = new Table(cities, { columns: ["Rank", "City", "Country", "Population"], height: 7, borderColor: 240 });

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "enter" { console.log(`Let's go to ${this.table.item[1]}!`); }
            default { this.table.key(key); }
        }
    }

    view() { return `${this.table.view()}\n\n${keyHelp({ "↑/↓": "move", enter: "go there", q: "quit" })}`; }
}

await run(new Cities());
