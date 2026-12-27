// Changes the colours of the terminal itself, which come back when it ends.
import { App, run, List, style, Column, TextField } from "ghost:terminal";

const Strong = style({ bold: true });

class Colors extends App {
    choices = new List({
        color: "Foreground",
        background: "Background",
    });
    field = new TextField({ placeholder: "#ff00ff", width: 20 });
    kind = null;
    problem = null;

    key(key) {
        if (this.kind == null) { return this.choose(key); }
        switch (key) {
            case "escape" { this.kind = null; }
            case "enter" { this.apply(); }
            default { this.field.key(key); }
        }
    }

    private choose(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "enter" {
                this.kind = this.choices.item;
                this.field.change("");
            }
            default { this.choices.key(key); }
        }
    }

    private apply() {
        try {
            this.window(if (this.kind == "color") { { color: this.field.text }; } else { { background: this.field.text }; });
            this.kind = null;
            this.problem = null;
        } catch (error) {
            this.problem = error.message;
        }
    }

    view() {
        if (this.kind == null) {
            return (
                <Column gap={1}>
                    <Strong>Choose a terminal-wide color to set:</Strong>
                    {this.choices}
                    ↑/↓ choose • enter pick • q quit
                </Column>
            );
        }

        return (
            <Column gap={1}>
                <Strong>Enter a {this.kind}:</Strong>
                {this.field}
                <Column>
                    {this.problem}
                    enter set • esc back
                </Column>
            </Column>
        );
    }
}

await run(new Colors());
