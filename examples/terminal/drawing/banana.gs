// Colours that fit what is behind them: `isDark` says which it is.
import { box, column, isDark, row, style } from "ghost:terminal";

const pick = (light, dark) => if (isDark) { dark; } else { light; };

const text = style({ color: pick("#696969", "#bdbdbd") });
const strong = style({ color: pick("#37cd96", "#22c78a"), bold: true });
const yes = style({ padding: [0, 3], color: "#fffcc2", background: "#ff6ad2" });
const no = style({
    padding: [0, 3],
    color: pick("#fdfce3", "#fbfae7"),
    background: pick("#988f95", "#978692"),
});

const question = text("Are you sure you want to eat that ") + strong("moderately ripe") + text(" banana?");

console.log(box(column([
    style({ width: 40, align: "center" })(question),
    row([yes("Yes"), no("No")], { gap: 2 }),
], { align: "center", gap: 1 }), {
    borderColor: pick("#c5adf9", "#864eff"),
    padding: [1, 3],
    margin: [1, 3],
}));
