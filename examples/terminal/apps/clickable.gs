// Windows that come where one clicks, can be dragged around, and go when their button is pressed.
import { App, box, isDark, overlay, run, style } from "ghost:terminal";
import "ghost:terminal";
import "ghost:math";
import "ghost:random";
import { adjectives, nouns } from "../data/words";

const [wide, high] = [36, 8];
// Where the button is in a window.
const corner = { column: wide - 18, row: high - 3 };
const text = style({ color: "#e7e1cc" });
const special = style({ color: if (isDark) { "#73f59f"; } else { "#43bf6d"; } });
const button = style({ padding: [0, 3], color: "#fff7db", background: "#6124df" });
const hotButton = style({ padding: [0, 3], color: "#fff7db", background: "#ff5f87" });
const pattern = style({ color: 238 });
const words = style({ color: 239, padding: [1, 2] });

const any = (list) => list[random.integer(0, list.length() - 1)];
const within = (number, most) => math.max(0, math.min(number, most));

class Window {
    x;
    y;
    word = `${any(adjectives)} ${any(nouns)}`;
    isHot = false;
    isButtonHot = false;

    constructor(x, y) {
        this.move(x - wide / 2, y - high / 2);
    }

    move(x, y) {
        this.x = within(x, terminal.width - wide);
        this.y = within(y, terminal.height - high);
    }

    has(x, y) { return x >= this.x and x < this.x + wide and y >= this.y and y < this.y + high; }

    hasButton(x, y) {
        const [column, row] = [x - this.x - corner.column, y - this.y - corner.row];
        return row == 0 and column >= 0 and column < 14;
    }

    view() {
        const window = box(`${special(this.word)} ${text("draws near. Command?")}`, {
            width: wide,
            height: high,
            padding: [1, 3],
            borderColor: if (this.isHot) { "#f25d94"; } else { "#874bfd"; },
        });
        return overlay(window, if (this.isButtonHot) { hotButton("Run Away"); } else { button("Run Away"); }, corner);
    }
}

class Desk extends App {
    windows = [];
    // The window that is dragged, and where it was taken.
    dragged = null;
    grip = [0, 0];
    pressed = null;

    key(key) { if (key == "q" or key == "escape") { this.quit(); } }

    private at(x, y) { return this.windows.reverse().find((window) => window.has(x, y)); }

    mouse(event) {
        const { column: x, row: y } = event;
        const window = this.at(x, y);
        for (let other in this.windows) {
            other.isHot = other == window;
            other.isButtonHot = other.isHot and other.hasButton(x, y);
        }
        switch (event.action) {
            case "press" {
                if (event.button != "left") { return; }
                this.pressed = window;
                if (window == null or window.hasButton(x, y)) { return; }
                this.dragged = window;
                this.grip = [x - window.x, y - window.y];
                this.windows = [...this.windows.filter((other) => other != window), window];
            }
            case "drag" { this.dragged?.move(x - this.grip[0], y - this.grip[1]); }
            case "release" {
                if (this.dragged == null) {
                    if (window == null and this.pressed == null) { this.windows.push(new Window(x, y)); }
                    if (window != null and window == this.pressed and window.hasButton(x, y)) {
                        this.windows = this.windows.filter((other) => other != window);
                    }
                }
                this.dragged = null;
                this.pressed = null;
            }
        }
    }

    view() {
        const count = this.windows.length();
        const help = if (count == 0) { "Click to spawn."; } else { `Drag to move. Click to spawn more than ${count}.`; };
        let picture = pattern((0..<terminal.height).map(() => "/".repeat(terminal.width)).join("\n"));
        picture = overlay(picture, words(`${help}\n\nPress q to quit.`), { column: 0, row: 0 });
        for (let window in this.windows) { picture = overlay(picture, window.view(), { column: window.x, row: window.y }); }
        return picture;
    }
}

await run(new Desk(), { fullScreen: true, mouse: true });
