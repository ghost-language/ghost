// Every colour that has a number, each beside the number it has.
import { Row, Text } from "ghost:terminal";

function swatches(first, last) {
    return (
        <Row gap={1}>
            {[...first..last].map(color => (
                <Row gap={1}>
                    <Text color={color} width={4} align="right">{color}</Text>
                    <Text background={color} width={6} />
                </Row>
            ))}
        </Row>
    );
}

const lines = [];
for (let first in [0, 6, 8, 14]) { lines.push(swatches(first, first + if (first % 8 == 0) { 5; } else { 1; })); }
lines.push("");
for (let step in 0..<36) { lines.push(swatches(16 + step * 6, 21 + step * 6)); }
lines.push("");
for (let step in 0..<4) { lines.push(swatches(232 + step * 6, 237 + step * 6)); }

console.log(lines.join("\n"));
