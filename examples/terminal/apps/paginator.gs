// A hundred things, ten at a time.
import { App, Pages, bullets, run } from "ghost:terminal";

const items = (0..<100).map((place) => `Item ${place}`);

class Paginator extends App {
    pages = new Pages(items, { size: 10 });

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "h" { this.pages.key("left"); }
            case "l" { this.pages.key("right"); }
            default { this.pages.key(key); }
        }
    }

    view() {
        return `\n  Paginator Example\n\n${bullets(this.pages.items)}\n\n  ${this.pages.view()}\n\n  h/l ←/→ page • q: quit\n`;
    }
}

await run(new Paginator());
