// A question with two buttons, in colours that fit what is behind them.
import { App, box, column, isDark, row, run, style } from "ghost:terminal";

const pick = (light, dark) => if (isDark) { dark; } else { light; };

const text = style({ color: pick("#696969", "#bdbdbd") });
const strong = style({ color: pick("#37cd96", "#22c78a"), bold: true });
const chosen = style({ padding: [0, 3], color: "#fffcc2", background: "#ff6ad2" });
const other = style({ padding: [0, 3], color: pick("#fdfce3", "#fbfae7"), background: pick("#988f95", "#978692") });

class Banana extends App {
    isYes = true;

    key(key) {
        switch (key) {
            case "left", "right", "h", "l", "tab" { this.isYes = !this.isYes; }
            case "enter" { this.quit(this.isYes); }
            case "y" { this.quit(true); }
            case "n" { this.quit(false); }
            case "q", "escape" { this.quit(); }
        }
    }

    view() {
        const [yes, no] = if (this.isYes) { [chosen, other]; } else { [other, chosen]; };
        const question = text("Are you sure you want to eat that ") + strong("moderately ripe") + text(" banana?");
        return box(column([
            style({ width: 40, align: "center" })(question),
            row([yes("Yes"), no("No")], { gap: 2 }),
        ], { align: "center", gap: 1 }), { borderColor: pick("#c5adf9", "#864eff"), padding: [1, 3], margin: [1, 3] });
    }
}

const answer = await run(new Banana(), { keep: false });
if (answer != null) {
    console.log(if (answer) { "Are you sure? It's not ripe yet."; } else { "Well, alright. It was probably good, though."; });
}
