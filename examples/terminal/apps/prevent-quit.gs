// Asks before it throws something away.
import { App, TextArea, box, keyHelp, run, style } from "ghost:terminal";

const quiet = style({ color: 241 });
const saved = style({ color: 170 });

class Editor extends App {
    area = new TextArea({ placeholder: "Only the best words", width: 50 });
    said = "";
    hasChanges = false;
    isLeaving = false;

    interrupt() { this.leave(); }

    leave() {
        if (this.hasChanges) { this.isLeaving = true; } else { this.quit(); }
    }

    key(key) {
        if (this.isLeaving) {
            if (key == "y" or key == "escape") { this.quit(); }
            this.isLeaving = false;
            return;
        }
        this.said = "";
        switch (key) {
            case "escape" { this.leave(); }
            case "ctrl+s" {
                this.said = "Changes saved!";
                this.hasChanges = false;
            }
            default {
                const before = this.area.text;
                this.area.key(key);
                this.hasChanges = this.hasChanges or this.area.text != before;
            }
        }
    }

    view() {
        if (this.isLeaving) {
            return box(`You have unsaved changes. Quit without saving? ${quiet("[yN]")}`, { padding: [1, 3], borderColor: 170 });
        }
        return `Type some important things.\n${this.area.view()}\n ${saved(this.said)}\n ${keyHelp({ "ctrl+s": "save", esc: "quit" })}`;
    }
}

await run(new Editor());
console.log("Very important. Thank you.");
