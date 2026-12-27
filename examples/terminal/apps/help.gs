// The keys that there are, in a line or in columns.
import { App, Row, run, style, Column, keyHelp } from "ghost:terminal";

const Chosen = style({ color: "#ff75b7" });

class Help extends App {
    last = null;
    isFull = false;

    key(key) {
        switch (key) {
            case "up", "k" { this.last = "↑"; }
            case "down", "j" { this.last = "↓"; }
            case "left", "h" { this.last = "←"; }
            case "right", "l" { this.last = "→"; }
            case "?" { this.isFull = !this.isFull; }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        return (
            <Column gap={2}>
                <Column>
                    {" "}
                    {if (this.last == null) { "Waiting for input..."; } else { <>You chose: <Chosen>{this.last}</Chosen></>; }}
                </Column>
                {if (this.isFull) {
                    <Row gap={4}>
                        {keyHelp({ "↑/k": "move up", "↓/j": "move down", "←/h": "move left", "→/l": "move right" }, { full: true })}
                        {keyHelp({ "?": "toggle help", q: "quit" }, { full: true })}
                    </Row>;
                } else {
                    keyHelp({ "?": "toggle help", q: "quit" });
                }}
            </Column>
        );
    }
}

await run(new Help());
