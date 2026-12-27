// A long text with its name above it and how far one has read below.
import "ghost:math";
import "ghost:terminal";
import { App, Row, run, style, Column, measure, Viewport } from "ghost:terminal";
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

        return (
            <Column>
                <Row align="center">
                    {title}
                    {line(title)}
                </Row>
                {this.page}
                <Row align="center">
                    {line(far)}
                    {far}
                </Row>
            </Column>
        );
    }
}

await run(new Pager(), { fullScreen: true, mouse: true });
