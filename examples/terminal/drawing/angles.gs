// Colours that cross a block at an angle.
import { Box, Column, Row, gradient, isDark, style } from "ghost:terminal";

const gradients = [
    { name: "Sunset Diagonal", colors: ["#ff6b6b", "#ffb74d", "#ffdfba"], angle: 45 },
    { name: "Ocean Wave", colors: ["#0077b6", "#48cae4", "#ade8f4"], angle: 90 },
    { name: "Forest Mist", colors: ["#228b22", "#90ee90", "#ffffe0"], angle: 135 },
    { name: "Purple Dream", colors: ["#9370db", "#dda0dd", "#ffb6c1"], angle: 180 },
    { name: "Fire Gradient", colors: ["#ff0000", "#ffa500", "#ffff00"], angle: 225 },
];

const Title = style({ bold: true, color: if (isDark) { "#e2e8f0"; } else { "#2d3748"; } });
const line = if (isDark) { "#a0aec0"; } else { "#718096"; };
const block = "█".repeat(30) + ("\n" + "█".repeat(30)).repeat(9);

const cards = gradients.map(({ name, colors, angle }) => (
    <Column>
        <Title>{name} ({angle}°)</Title>
        <Box padding={0} borderColor={line}>{gradient(block, colors, { angle })}</Box>
    </Column>
));

console.log(<Row gap={2}>{cards.slice(0, 2)}</Row>);
console.log(<Row gap={2}>{cards.slice(2, 4)}</Row>);
console.log(cards[4]);
