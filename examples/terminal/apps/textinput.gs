// Asks for one line of text.
import { App, TextField, run } from "ghost:terminal";

class Question extends App {
    field = new TextField({ placeholder: "Pikachu", width: 20, limit: 156 });

    key(key) {
        switch (key) {
            case "enter", "escape" { this.quit(this.field.text); }
            default { this.field.key(key); }
        }
    }

    paste(text) { this.field.paste(text); }
    view() { return `What’s your favorite Pokémon?\n\n> ${this.field.view()}\n\n(esc to quit)`; }
}

await run(new Question());
