// A question with two buttons, in colours that fit what is behind them.
import { App, Box, Row, run, Text, style, Column, isDark } from "ghost:terminal";

const pick = (light, dark) => if (isDark) { dark; } else { light; };

const Plain = style({ color: pick("#696969", "#bdbdbd") });
const Strong = style({ color: pick("#37cd96", "#22c78a"), bold: true });
const Chosen = style({ padding: [0, 3], color: "#fffcc2", background: "#ff6ad2" });
const Other = style({ padding: [0, 3], color: pick("#fdfce3", "#fbfae7"), background: pick("#988f95", "#978692") });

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
        const [Yes, No] = if (this.isYes) { [Chosen, Other]; } else { [Other, Chosen]; };

        return (
            <Box borderColor={pick("#c5adf9", "#864eff")} padding={[1, 3]} margin={[1, 3]}>
                <Column align="center" gap={1}>
                    <Text width={40} align="center">
                        <Plain>Are you sure you want to eat that <Strong>moderately ripe</Strong> banana?</Plain>
                    </Text>
                    <Row gap={2}>
                        <Yes>Yes</Yes>
                        <No>No</No>
                    </Row>
                </Column>
            </Box>
        );
    }
}

const answer = await run(new Banana(), { keep: false });
if (answer != null) {
    console.log(if (answer) { "Are you sure? It's not ripe yet."; } else { "Well, alright. It was probably good, though."; });
}
