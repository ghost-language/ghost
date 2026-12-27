// A form with a few fields and a button.
import { App, run, style, TextField } from "ghost:terminal";

const bright = style({ color: 205 });
const calm = style({ color: 240 });

class Form extends App {
    fields = [
        new TextField({ placeholder: "Nickname", limit: 32 }),
        new TextField({ placeholder: "Email", limit: 64, isFocused: false }),
        new TextField({ placeholder: "Password", limit: 32, secret: true, isFocused: false }),
    ];
    // The field that has the keys, or the button after the last one.
    at = 0;

    key(key) {
        const count = this.fields.length() + 1;
        switch (key) {
            case "escape" { return this.quit(); }
            case "enter" {
                if (this.at == count - 1) { return this.quit(this.fields.map((field) => field.text)); }
                this.at += 1;
            }
            case "tab", "down" { this.at = (this.at + 1) % count; }
            case "shift+tab", "up" { this.at = (this.at + count - 1) % count; }
            default { this.fields[this.at]?.key(key); }
        }
        for (let place, field in this.fields) { field.isFocused = place == this.at; }
    }

    paste(text) { this.fields[this.at]?.paste(text); }

    view() {
        const lines = this.fields.map((field, place) => {
            return if (place == this.at) { bright("> ") + bright(field.view()); } else { "> " + field.view(); };
        });
        const button = if (this.at == this.fields.length()) { bright("[ Submit ]"); } else { `[ ${calm("Submit")} ]`; };

        return `${lines.join("\n")}\n\n${button}\n\n${calm("tab: next • enter: submit • esc: quit")}`;
    }
}

await run(new Form());
