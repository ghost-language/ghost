// What was said above, and what will be said below.
import { App, TextArea, Viewport, run, style, wrap } from "ghost:terminal";
import "ghost:terminal";

const sender = style({ color: 5 });
const welcome = "Welcome to the chat room!\nType a message and press Enter to send.";

class Chat extends App {
    messages = [];
    page = new Viewport(welcome, { width: terminal.width, height: terminal.height - 5, bar: false });
    area = new TextArea({ placeholder: "Send a message...", width: terminal.width - 2, height: 3 });

    key(key) {
        switch (key) {
            case "escape" { this.quit(); }
            case "enter" {
                if (this.area.text == "") { return; }
                this.messages.push(sender("You: ") + this.area.text);
                this.page.change(this.messages.join("\n"));
                this.page.go(this.page.last);
                this.area.change("");
            }
            default { this.area.key(key); }
        }
    }

    resize(width, height) {
        this.page.resize(width, height - 5);
        this.area.width = width - 2;
    }

    view() {
        const area = this.area.view().split("\n").map((line) => `┃ ${line}`).join("\n");
        return `${this.page.view()}\n\n${area}`;
    }
}

await run(new Chat());
