// Every part of `ghost:terminal`, a tab for each kind. Run it in a terminal.

import "ghost:math";
import {
    App, Box, Row, run, List, Tabs, Text, Pages, Table, Timer, meter, style, Column, Motion, Spinner,
    keyHelp, TextArea, Viewport, markdown, Stopwatch, TextField, FilePicker,
} from "ghost:terminal";

const Strong = style({ bold: true });
const Quiet = style({ dim: true });

const fruits = ["Grapefruit", "Yuzu", "Citron", "Kumquat", "Pomelo", "Lime", "Bergamot", "Clementine", "Tangerine", "Satsuma", "Ugli", "Lemon"];

const towns = [
    { town: "Tokyo", country: "Japan", people: "37,274,000" },
    { town: "Delhi", country: "India", people: "32,065,760" },
    { town: "Shanghai", country: "China", people: "28,516,904" },
    { town: "Dhaka", country: "Bangladesh", people: "22,478,116" },
    { town: "São Paulo", country: "Brazil", people: "22,429,800" },
    { town: "Mexico City", country: "Mexico", people: "22,085,140" },
    { town: "Cairo", country: "Egypt", people: "21,750,020" },
    { town: "Beijing", country: "China", people: "21,333,332" },
];

const story = markdown("# Marmalade\n\nThe **Romans** learned from the Greeks that quinces slowly cooked with honey would *set* when cool.\n\n- Take 2 kilos of oranges\n- Add as much sugar\n- Stir for an hour\n\n> It became a favourite treat of Anne Boleyn.\n\n```ghost\nconst jar = new Jar(\"orange\");\njar.close();\n```\n\nIn 1524 Henry VIII received a box of marmalade from Mr. Hull of Exeter. This was probably *marmelada*, a solid quince paste from Portugal, still made and sold in southern Europe today.", { width: 50 });

// Something with its name above it.
function Named({ name, children }) {
    return (
        <Column gap={1}>
            <Strong>{name}</Strong>
            {children}
        </Column>
    );
}

// A box that has another colour while its part has the keys.
function Field({ name, width, isHere, children }) {
    return (
        <Box title={name} width={width} borderColor={isHere ? "#7d56f4" : null}>{children}</Box>
    );
}

class Gallery extends App {
    private tabs = new Tabs(["Lists", "Tables", "Text", "Pages", "Files", "Motion"], { width: 76, color: "#7d56f4" });

    private list = new List(fruits, { height: 6, search: true });
    private many = new List(fruits, { height: 6, many: true });
    private table = new Table(towns, { height: 6, columns: { town: "Town", country: "Country", people: "People" } });
    private name = new TextField({ placeholder: "Your name", width: 20 });
    private town = new TextField({ placeholder: "A town", width: 20, suggestions: towns.map((row) => row.town) });
    private word = new TextField({ text: "marmalade", width: 20, secret: true });
    private notes = new TextArea({ text: "Notes go on for as long as you like,\nand break where a word ends.", width: 34, height: 7, numbers: true });
    private view1 = new Viewport(story, { width: 54, height: 11 });
    private pages = new Pages(fruits, { size: 5 });
    private files = new FilePicker({ height: 8 });
    private spinners = ["dots", "line", "points", "pulse", "bounce", "moon", "globe"].map((kind) => new Spinner({ kind, title: kind }));
    private watch = new Stopwatch();
    private timer = new Timer(90 * 1000);
    private share = new Motion(0.2, { time: 700, ease: "inOut" });
    private ball = new Motion(0, { time: 1200, ease: "spring" });

    // Which part of the open tab has the keys.
    private at = 0;

    start() {
        this.watch.start();
        this.timer.start();
        this.every(1500, () => {
            this.share.to(if (this.share.goal < 0.5) { 0.9; } else { 0.2; });
            this.ball.to(if (this.ball.goal == 0) { 26; } else { 0; });
        });
    }

    private get parts() {
        return switch (this.tabs.name) {
            case "Lists" { [this.list, this.many]; }
            case "Tables" { [this.table]; }
            case "Text" { [this.name, this.town, this.word, this.notes]; }
            case "Pages" { [this.view1, this.pages]; }
            case "Files" { [this.files]; }
            default { [this.watch]; }
        };
    }

    key(key) {
        switch (key) {
            case "ctrl+right" { this.tabs.key("right"); this.at = 0; }
            case "ctrl+left" { this.tabs.key("left"); this.at = 0; }
            case "ctrl+n" { this.at = (this.at + 1) % this.parts.length(); }
            case "ctrl+q" { this.quit(); }
            default { this.parts[this.at].key(key); }
        }
        for (let place, part in [this.name, this.town, this.word, this.notes]) { part.isFocused = place == this.at; }
    }

    paste(text) { this.parts[this.at].paste(text); }
    mouse(event) { this.parts[this.at].mouse(event); }

    private get page() {
        const share = this.share.value;

        return switch (this.tabs.name) {
            case "Lists" {
                <Row gap={12}>
                    <Named name="One">{this.list}</Named>
                    <Named name="Several">{this.many}</Named>
                </Row>;
            }
            case "Tables" { this.table; }
            case "Text" {
                <Row gap={3}>
                    <Column>
                        <Field name="Name" width={24} isHere={this.at == 0}>{this.name}</Field>
                        <Field name="Town" width={24} isHere={this.at == 1}>{this.town}</Field>
                        <Field name="Password" width={24} isHere={this.at == 2}>{this.word}</Field>
                    </Column>
                    <Field name="Notes" isHere={this.at == 3}>{this.notes}</Field>
                </Row>;
            }
            case "Pages" {
                <Row gap={4}>
                    {this.view1}
                    <Column>
                        {this.pages.items}
                        {" "}
                        {this.pages}
                    </Column>
                </Row>;
            }
            case "Files" { this.files; }
            default {
                <Row gap={8}>
                    <Column>{this.spinners}</Column>
                    <Column gap={1}>
                        {meter(share, { width: 36 })}
                        {meter(share, { width: 36, color: ["#5a56e0", "#ee6ff8"] })}
                        {meter(share, { width: 36, color: ["#ff7ccb", "#fdff8c"] })}
                        {" ".repeat(math.round(math.max(0, this.ball.value))) + "●"}
                        <Column>
                            <Row gap={2}>{this.watch}<Quiet>since you began</Quiet></Row>
                            <Row gap={3}>{this.timer}<Quiet>to go</Quiet></Row>
                        </Column>
                    </Column>
                </Row>;
            }
        };
    }

    view() {
        return (
            <Column gap={1}>
                {this.tabs}
                <Text height={13} padding={[0, 1]}>{this.page}</Text>
                {" "}{keyHelp({ "ctrl+←/→": "tab", "ctrl+n": "next part", "↑/↓": "move", "ctrl+q": "quit" })}
            </Column>
        );
    }
}

await run(new Gallery(), { fullScreen: true, mouse: true });
