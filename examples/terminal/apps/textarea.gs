// Room for more than one line.
import { App, TextArea, run } from "ghost:terminal";

class Story extends App {
    area = new TextArea({ placeholder: "Once upon a time...", numbers: true, width: 40 });

    key(key) {
        switch (key) {
            case "escape" { this.quit(this.area.text); }
            default { this.area.key(key); }
        }
    }

    paste(text) { this.area.paste(text); }
    view() { return `Tell me a story.\n\n${this.area.view()}\n\n(esc to quit)`; }
}

await run(new Story());
