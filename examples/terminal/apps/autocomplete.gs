// Shows what is probably meant. The originals ask GitHub for the names; these are written here.
import { App, TextField, keyHelp, run } from "ghost:terminal";

const names = [
    "bubbletea", "bubbles", "charm", "glamour", "glow", "gum", "harmonica", "huh", "lipgloss", "log",
    "melt", "mods", "pop", "skate", "soft-serve", "vhs", "wish", "wishlist",
];

class Repository extends App {
    field = new TextField({ placeholder: "repository", width: 40, limit: 50, suggestions: names });

    key(key) {
        switch (key) {
            case "enter", "escape" { this.quit(this.field.text); }
            default { this.field.key(key); }
        }
    }

    view() {
        return `What’s your favorite Charm repository?\n\ncharmbracelet/${this.field.view()}\n\n` +
            keyHelp({ tab: "complete", esc: "quit" });
    }
}

await run(new Repository());
