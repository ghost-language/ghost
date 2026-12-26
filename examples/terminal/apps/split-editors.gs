// As many editors beside each other as one wants.
import { App, TextArea, box, keyHelp, row, run } from "ghost:terminal";
import "ghost:terminal";
import "ghost:math";

class Editors extends App {
    editors = [this.editor(), this.editor()];
    at = 0;

    start() { this.fit(); }
    resize() { this.fit(); }

    private editor() { return new TextArea({ placeholder: "Type something", numbers: true }); }

    private fit() {
        for (let place, editor in this.editors) {
            editor.width = math.floor(terminal.width / this.editors.length()) - 4;
            editor.height = terminal.height - 4;
            editor.isFocused = place == this.at;
        }
    }

    key(key) {
        const count = this.editors.length();
        switch (key) {
            case "escape" { return this.quit(); }
            case "tab" { this.at = (this.at + 1) % count; }
            case "shift+tab" { this.at = (this.at + count - 1) % count; }
            case "ctrl+n" { if (count < 6) { this.editors.push(this.editor()); } }
            case "ctrl+w" {
                if (count > 1) { this.editors.pop(); }
                this.at = math.min(this.at, this.editors.length() - 1);
            }
            default { this.editors[this.at].key(key); }
        }
        this.fit();
    }

    view() {
        const all = this.editors.map((editor, place) => {
            return box(editor.view(), { borderColor: if (place == this.at) { 57; } else { 236; } });
        });
        const help = { tab: "next", "shift+tab": "prev", "ctrl+n": "add an editor", "ctrl+w": "remove an editor", esc: "quit" };
        return `${row(all)}\n\n${keyHelp(help)}`;
    }
}

await run(new Editors(), { fullScreen: true });
