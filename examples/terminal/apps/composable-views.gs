// Two apps inside of another, one of which has the keys.
import { App, Row, run, Text, Timer, style, Column, Spinner } from "ghost:terminal";

const kinds = ["line", "dot", "dots", "jump", "pulse", "points", "globe", "moon", "monkey"];
const Help = style({ color: 241 });

const empty = { top: " ", right: " ", bottom: " ", left: " " };

function Pane({ isFocused, children }) {
    return (
        <Text
            width={17}
            height={7}
            align="center"
            vertical="center"
            border={isFocused ? "square" : empty}
            borderColor={69}
        >
            {children}
        </Text>
    );
}

class Both extends App {
    timer = new Timer(60000);
    spinner = new Spinner({ kind: kinds[0], color: 69 });
    kind = 0;
    isTimer = true;

    start() { this.timer.start(); }

    key(key) {
        switch (key) {
            case "q", "escape" { this.quit(); }
            case "tab" { this.isTimer = !this.isTimer; }
            case "n" {
                if (this.isTimer) {
                    this.timer = new Timer(60000);
                    this.timer.start();
                } else {
                    this.kind = (this.kind + 1) % kinds.length();
                    this.spinner = new Spinner({ kind: kinds[this.kind], color: 69 });
                }
            }
        }
    }

    view() {
        return (
            <Column>
                <Row>
                    <Pane isFocused={this.isTimer}>{this.timer}</Pane>
                    <Pane isFocused={!this.isTimer}>{this.spinner}</Pane>
                </Row>
                <Help>tab: focus next • n: new {this.isTimer ? "timer" : "spinner"} • q: exit</Help>
            </Column>
        );
    }
}

await run(new Both());
