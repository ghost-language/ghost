// Colours that fit what is behind them: `isDark` says which it is.
import { Box, Row, Text, style, Column, isDark } from "ghost:terminal";

const pick = (light, dark) => if (isDark) { dark; } else { light; };

const Plain = style({ color: pick("#696969", "#bdbdbd") });
const Strong = style({ color: pick("#37cd96", "#22c78a"), bold: true });
const Yes = style({ padding: [0, 3], color: "#fffcc2", background: "#ff6ad2" });
const No = style({
    padding: [0, 3],
    color: pick("#fdfce3", "#fbfae7"),
    background: pick("#988f95", "#978692"),
});

console.log(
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
