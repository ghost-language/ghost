// The example of Lip Gloss, https://github.com/charmbracelet/lipgloss, with `ghost:terminal`.

import { Row, Text, blend, style, Column, borders, measure, gradient } from "ghost:terminal";

const wide = 96;

const subtle = "#383838";
const highlight = "#7d56f4";
const special = "#73f59f";
const cream = "#fff7db";

const Quiet = style({ color: subtle });
const Link = style({ color: special });

// Tabs

const rounded = borders.rounded;
const Tab = style({ border: { ...rounded, bottomLeft: "┴", bottomRight: "┴" }, borderColor: highlight, padding: [0, 1] });
const open = { ...rounded, bottom: " ", bottomLeft: "┘", bottomRight: "└" };
const Line = style({ border: { bottom: "─" }, borderColor: highlight });

function Tabs({ names, chosen }) {
    const all = (
        <Row>
            {names.map(name => if (name == chosen) { <Tab border={open}>{name}</Tab>; } else { <Tab>{name}</Tab>; })}
        </Row>
    );

    return (
        <Row align="bottom">
            <Line> </Line>
            {all}
            <Line width={wide - measure(all) - 1} />
        </Row>
    );
}

// Title

const corners = { top: ["#f25d94", "#edff82"], bottom: ["#643aff", "#14f9d5"] };

// A list of colours for each line, from four corners to what is between them.
function grid(columns, lines) {
    const left = blend([corners.top[0], corners.bottom[0]], lines);
    const right = blend([corners.top[1], corners.bottom[1]], lines);

    return left.map((color, place) => blend([color, right[place]], columns));
}

function Title() {
    return (
        <Column>
            {grid(2, 5).map((colors, place) => (
                <Text color={cream} background={colors[0]} italic padding={[0, 1]} margin={{ left: place * 2 }}>
                    Lip Gloss
                </Text>
            ))}
        </Column>
    );
}

function About() {
    return (
        <Column>
            Style Definitions for Nice Terminal Layouts
            <Text border={{ top: "─" }} borderColor={subtle}>
                From Charm <Quiet>•</Quiet> <Link>https://github.com/charmbracelet/lipgloss</Link>
            </Text>
        </Column>
    );
}

// Dialog

const Button = style({ color: cream, background: "#888b7e", padding: [0, 3] });

function Dialog() {
    return (
        <Text border="rounded" borderColor="#874bfd" padding={[1, 0]}>
            <Column align="center" gap={1}>
                <Text width={50} align="center">
                    {gradient("Are you sure you want to eat marmalade?", ["#f25d94", "#edff82"])}
                </Text>
                <Row gap={2}>
                    <Button background="#f25d94" underline>Yes</Button>
                    <Button>Maybe</Button>
                </Row>
            </Column>
        </Text>
    );
}

// Lists

const List = style({ border: { right: "│" }, borderColor: subtle, width: 32, height: 8, margin: { right: 2 } });
const Heading = style({ border: { bottom: "─" }, borderColor: subtle });
const Done = style({ color: "#696969", strike: true });

function Item({ isDone, children }) {
    return if (isDone) { <Row><Link>✓ </Link><Done>{children}</Done></Row>; } else { <Row>{"  "}{children}</Row>; };
}

// History

const History = style({ color: "#fafafa", background: highlight, padding: [1, 2], width: 30, height: 19 });

// Status

const Nugget = style({ color: "#fffdf5", padding: [0, 1] });

function Status() {
    const state = <Nugget background="#ff5f87">STATUS</Nugget>;
    const rest = (
        <Row>
            <Nugget background="#a550df">UTF-8</Nugget>
            <Nugget background="#6124df">🍥 Fish Cake</Nugget>
        </Row>
    );

    return (
        <Row>
            {state}
            <Nugget color="#c1c6b2" background="#353533" width={wide - measure(state) - measure(rest)}>Ravishing</Nugget>
            {rest}
        </Row>
    );
}

console.log(
    <Text padding={[1, 2]}>
        <Column gap={1}>
            <Tabs names={["Lip Gloss", "Blush", "Eye Shadow", "Mascara", "Foundation"]} chosen="Lip Gloss" />

            <Row gap={5} align="center">
                <Title />
                <About />
            </Row>

            <Text width={wide} height={9} align="center" vertical="center" fill="猫咪" fillColor={subtle}>
                <Dialog />
            </Text>

            <Row>
                <List>
                    <Heading>Citrus Fruits to Try</Heading>
                    <Item isDone>Grapefruit</Item>
                    <Item isDone>Yuzu</Item>
                    <Item>Citron</Item>
                    <Item>Kumquat</Item>
                    <Item>Pomelo</Item>
                </List>
                <List>
                    <Heading>Actual Lip Gloss Vendors</Heading>
                    <Item>Glossier</Item>
                    <Item>Claire‘s Boutique</Item>
                    <Item isDone>Nyx</Item>
                    <Item>Mac</Item>
                    <Item isDone>Milk</Item>
                </List>
                <Column>
                    {grid(14, 8).map(line => <Row>{line.map(color => <Text background={color}>{"  "}</Text>)}</Row>)}
                </Column>
            </Row>

            <Row gap={3}>
                <History align="right">
                    The Romans learned from the Greeks that quinces slowly cooked with honey would “set” when cool. The
                    Apicius gives a recipe for preserving whole quinces, stems and leaves attached, in a bath of honey
                    diluted with defrutum: Roman marmalade. Preserves of quince and lemon appear (along with rose, apple,
                    plum and pear) in the Book of ceremonies of the Byzantine Emperor Constantine VII Porphyrogennetos.
                </History>
                <History align="center">
                    Medieval quince preserves, which went by the French name cotignac, produced in a clear version and a
                    fruit pulp version, began to lose their medieval seasoning of spices in the 16th century. In the 17th
                    century, La Varenne provided recipes for both thick and clear cotignac.
                </History>
                <History>
                    In 1524, Henry VIII, King of England, received a “box of marmalade” from Mr. Hull of Exeter. This was
                    probably marmelada, a solid quince paste from Portugal, still made and sold in southern Europe today. It
                    became a favourite treat of Anne Boleyn and her ladies in waiting.
                </History>
            </Row>

            <Status />
        </Column>
    </Text>
);
