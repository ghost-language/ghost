// Tabs, and what each of them has below it.
import { App, Tabs, run, style } from "ghost:terminal";

const pages = {
    "Lip Gloss": "Lip Gloss Tab",
    "Blush": "Blush Tab",
    "Eye Shadow": "Eye Shadow Tab",
    "Mascara": "Mascara Tab",
    "Foundation": "Foundation Tab",
};
const color = "#7d56f4";

const page = style({ width: 62, padding: [1, 0], align: "center" });

class Pages extends App {
    tabs = new Tabs(pages.keys(), { color: color, width: 66 });

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "l", "n" { this.tabs.key("right"); }
            case "h", "p" { this.tabs.key("left"); }
            default { this.tabs.key(key); }
        }
    }

    view() { return style({ margin: [1, 2] })(this.tabs.view(page(pages[this.tabs.name]))); }
}

await run(new Pages());
