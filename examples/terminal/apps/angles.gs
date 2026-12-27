// Colours that cross a block, whose size and angle can be changed.
import "ghost:math";
import "ghost:terminal";
import { App, Box, run, Text, style, Column, gradient } from "ghost:terminal";

const gradients = [
    ["#ff6b6b", "#ffb74d", "#ffdfba"],
    ["#0077b6", "#48cae4", "#ade8f4"],
    ["#228b22", "#90ee90", "#ffffe0"],
    ["#9370db", "#dda0dd", "#ffb6c1"],
    ["#9900ff", "#00fa68", "#ed5353"],
];
const Info = style({ color: "#888888" });
const Controls = style({ color: "#666666" });

class Angles extends App {
    wide = 20;
    high = 10;
    angle = 45;
    colors = gradients[0];

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "a" { this.angle = (this.angle + 15) % 360; }
            case "d" { this.angle = (this.angle + 345) % 360; }
            case "left" { this.size(this.wide - 2, this.high); }
            case "right" { this.size(this.wide + 2, this.high); }
            case "up" { this.size(this.wide, this.high - 1); }
            case "down" { this.size(this.wide, this.high + 1); }
            case "1", "2", "3", "4", "5" { this.colors = gradients[key.toNumber() - 1]; }
        }
    }

    mouse(event) { if (event.action == "press") { this.size(event.column, event.row); } }

    private size(wide, high) {
        this.wide = math.max(5, math.min(wide, terminal.width - 2));
        this.high = math.max(3, math.min(high, terminal.height - 6));
    }

    view() {
        const block = (0..<this.high).map(() => "█".repeat(this.wide)).join("\n");

        return (
            <Column gap={1}>
                <Text height={terminal.height - 4}>
                    <Box padding={0} borderColor={["#ff388b", "#6b50ff", "#12c78f", "#6b50ff", "#eb4268"]}>
                        {gradient(block, this.colors, { angle: this.angle })}
                    </Box>
                </Text>
                <Info>Size: {this.wide}x{this.high} | Angle: {this.angle}° | Colors: {this.colors.length()}</Info>
                <Controls>
                    Controls: a/d (angle) | ←→ (width) | ↑↓ (height) | 1-{gradients.length()} (color scheme) | mouse click
                </Controls>
            </Column>
        );
    }
}

await run(new Angles(), { fullScreen: true, mouse: true });
