// What an app was asked for is what `run()` answers.
import { App, run } from "ghost:terminal";

const choices = ["Taro", "Coffee", "Lychee"];

class Choice extends App {
    at = 0;

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "enter" { this.quit(choices[this.at]); }
            case "down", "j" { this.at = (this.at + 1) % choices.length(); }
            case "up", "k" { this.at = (this.at + choices.length() - 1) % choices.length(); }
        }
    }

    view() {
        const lines = choices.map((name, place) => `${if (place == this.at) { "(•)"; } else { "( )"; }} ${name}`);

        return `What kind of Bubble Tea would you like to order?\n\n${lines.join("\n")}\n\n(press q to quit)`;
    }
}

const choice = await run(new Choice());
if (choice != null) { console.log(`\n---\nYou chose ${choice}!`); }
