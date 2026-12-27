// A planet that can be moved around, drawn with two spots in each letter.
import "ghost:math";
import { App, run, Text, pixels, Overlay } from "ghost:terminal";

const size = 24;
const help = "Bubble Tea images\n\narrows  move\nspace   hide\na       alt screen\nctrl+z  suspend\nq       quit";

const hex = (number) => {
    const digits = "0123456789abcdef";
    const whole = math.round(math.max(0, math.min(1, number)) * 255);

    return digits[math.floor(whole / 16)] + digits[whole % 16];
};

// A colour from its place on the wheel and how light it is.
function wheel(hue, light) {
    const part = (n) => {
        const k = (n + hue * 12) % 12;

        return hex(light - 0.8 * math.min(light, 1 - light) * math.max(-1, math.min(k - 3, 9 - k, 1)));
    };

    return "#" + part(0) + part(8) + part(4);
}

const planet = pixels((0..<size).map((row) => (0..<size).map((column) => {
    const [x, y] = [(column + 0.5) * 2 / size - 1, (row + 0.5) * 2 / size - 1];
    if (x * x + y * y > 1) { return null; }
    const light = 1 - 0.6 * math.sqrt((x + 0.4) * (x + 0.4) + (y + 0.4) * (y + 0.4));

    return wheel(math.atan2(y, x) / (2 * math.pi) + 0.5, math.max(light, 0.1));
})));

class Picture extends App {
    x = 22;
    y = 0;
    isHidden = false;
    isFull = false;

    key(key) {
        switch (key) {
            case "left" { this.x = math.max(0, this.x - 1); }
            case "right" { this.x += 1; }
            case "up" { this.y = math.max(0, this.y - 1); }
            case "down" { this.y += 1; }
            case " " { this.isHidden = !this.isHidden; }
            case "a" {
                this.isFull = !this.isFull;
                this.window({ fullScreen: this.isFull });
            }
            case "ctrl+z" { this.suspend(); }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        return (
            <Overlay column={this.x} row={this.y}>
                <Text width={this.x + size} height={this.y + size / 2}>{help}</Text>
                {if (!this.isHidden) { planet; }}
            </Overlay>
        );
    }
}

await run(new Picture());
