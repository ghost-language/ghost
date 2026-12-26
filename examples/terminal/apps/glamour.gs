// Markdown in a window of its own.
import { App, Box, Column, Viewport, markdown, run, style } from "ghost:terminal";
import { menu } from "../data/menu";

const Help = style({ color: 241 });

class Menu extends App {
    page = new Viewport(markdown(menu, { width: 72 }), { width: 74, height: 20 });

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            default { this.page.key(key); }
        }
    }

    view() {
        return (
            <Column>
                <Box borderColor={62}>{this.page}</Box>
                <Help>{"  "}↑/↓: Navigate • q: Quit</Help>
            </Column>
        );
    }
}

await run(new Menu());
