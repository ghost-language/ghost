// Two cards, one of which is in front of the other.
import { App, box, overlay, run, style } from "ghost:terminal";

const quiet = style({ color: "#605f6b" });

function card(text) {
    return box(text, { width: 20, height: 10, align: "center", vertical: "center", borderColor: "#6b50ff" });
}

class Cards extends App {
    isTurned = false;

    key(key) {
        if (key == "q" or key == "escape") { return this.quit(); }
        this.isTurned = !this.isTurned;
    }

    view() {
        const hello = { block: card("Hello"), place: { column: 0, row: 0 } };
        const goodbye = { block: card("Goodbye"), place: { column: 10, row: 2 } };
        const [back, front] = if (this.isTurned) { [goodbye, hello]; } else { [hello, goodbye]; };
        const table = style({ width: 60, height: 12 })("");
        return overlay(overlay(table, back.block, back.place), front.block, front.place) +
            quiet("\nPress any key to swap the cards, or q to quit.");
    }
}

await run(new Cards());
