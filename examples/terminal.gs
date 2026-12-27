import { Box, Row, bars, style, table, Column, bullets, gradient, sparkline } from "ghost:terminal";

const Dim = style({ dim: true });
const good = style({ color: "green", bold: true });
const bad = style({ color: "red", bold: true });

const towers = [
    { name: "Arrow", cost: 100, range: 3, state: good("ready") },
    { name: "Frost", cost: 250, range: 2.5, state: good("ready") },
    { name: "Cannon", cost: 400, range: 4, state: bad("broken") },
];

const waves = [4, 9, 7, 14, 12, 21, 18, 30];

const title = gradient("T O W E R   D E F E N S E", ["pink", "purple", "teal"]);
const kills = bars({ Arrow: 42, Frost: 17, Cannon: 8 }, { width: 30, color: "purple" });
const next = bullets(["repair the cannon", "build a wall", ["stone, not wood"]]);

console.log(
    <Column gap={1}>
        {title}
        <Dim>{towers.length()} towers, wave {waves.length()}</Dim>
        {table(towers)}
        <Row gap={1}>
            <Box title="Kills">{kills}</Box>
            <Box title="Enemies">
                {sparkline(waves)}
                <Dim>per wave</Dim>
            </Box>
        </Row>
        <Box title="To do" borderColor="teal">{next}</Box>
    </Column>
);
