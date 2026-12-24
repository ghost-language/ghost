// A long text with its name above it and how far one has read below.
import { App, Viewport, measure, row, run, style } from "ghost:terminal";
import "ghost:terminal";
import "ghost:math";
import { artichoke } from "../data/artichoke";

const edge = { top: "─", bottom: "─", left: "│", right: "│", topLeft: "╭", topRight: "╮", bottomLeft: "╰", bottomRight: "╯" };
const name = style({ border: { ...edge, right: "├" }, padding: [0, 1] });
const share = style({ border: { ...edge, left: "┤" }, padding: [0, 1] });
const found = style({ background: 212, color: 0 });

const text = artichoke.split("artichoke").join(found("artichoke"));

class Pager extends App {
    page = new Viewport(text, { width: terminal.width, height: terminal.height - 6, bar: false, numbers: true });

    resize(width, height) { this.page.resize(width, height - 6); }

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            default { this.page.key(key); }
        }
    }

    mouse(event) { this.page.mouse(event); }

    view() {
        const title = name("Mr. Pager");
        const far = share(`${math.round(this.page.share * 100)}%`);
        const line = (block) => "─".repeat(math.max(0, terminal.width - measure(block)));
        return [
            row([title, line(title)], { align: "center" }),
            this.page.view(),
            row([line(far), far], { align: "center" }),
        ].join("\n");
    }
}

await run(new Pager(), { fullScreen: true, mouse: true });
