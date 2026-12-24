// Markdown in a window of its own.
import { App, Viewport, box, markdown, run, style } from "ghost:terminal";
import { menu } from "../data/menu";

const help = style({ color: 241 });

class Menu extends App {
    page = new Viewport(markdown(menu, { width: 72 }), { width: 74, height: 20 });

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            default { this.page.key(key); }
        }
    }

    view() { return box(this.page.view(), { borderColor: 62 }) + help("\n  ↑/↓: Navigate • q: Quit\n"); }
}

await run(new Menu());
