// Every part of `ghost:terminal`, a tab for each kind. Run it in a terminal.

import "ghost:math";
import {
    App, FilePicker, List, Motion, Pages, Spinner, Stopwatch, Table, Tabs, TextArea, TextField, Timer, Viewport,
    box, column, keyHelp, markdown, meter, row, run, style,
} from "ghost:terminal";

const strong = style({ bold: true });
const quiet = style({ dim: true });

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
function named(name, part) {
    return column([strong(name), part], { gap: 1 });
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
        switch (this.tabs.name) {
            case "Lists" { return row([named("One", this.list.view()), named("Several", this.many.view())], { gap: 12 }); }
            case "Tables" { return this.table.view(); }
            case "Text" {
                const field = (label, part, place) => box(part.view(), { title: label, width: 24, borderColor: if (this.at == place) { "#7d56f4"; } else { null; } });
                const fields = column([field("Name", this.name, 0), field("Town", this.town, 1), field("Password", this.word, 2)]);
                return row([fields, box(this.notes.view(), { title: "Notes", borderColor: if (this.at == 3) { "#7d56f4"; } else { null; } })], { gap: 3 });
            }
            case "Pages" { return row([this.view1.view(), column([...this.pages.items, "", this.pages.view()])], { gap: 4 }); }
            case "Files" { return this.files.view(); }
        }
        const share = this.share.value;
        const bars = column([
            meter(share, { width: 36 }),
            meter(share, { width: 36, color: ["#5a56e0", "#ee6ff8"] }),
            meter(share, { width: 36, color: ["#ff7ccb", "#fdff8c"] }),
            " ".repeat(math.round(math.max(0, this.ball.value))) + "●",
        ], { gap: 1 });
        const clocks = `${this.watch.view()}  ${quiet("since you began")}\n${this.timer.view()}   ${quiet("to go")}`;
        return row([column(this.spinners.map((spinner) => spinner.view())), column([bars, clocks], { gap: 1 })], { gap: 8 });
    }

    view() {
        const help = keyHelp({ "ctrl+←/→": "tab", "ctrl+n": "next part", "↑/↓": "move", "ctrl+q": "quit" });
        const page = style({ height: 13, padding: [0, 1] })(this.page);
        return column([this.tabs.view(), page, " " + help], { gap: 1 });
    }
}

await run(new Gallery(), { fullScreen: true, mouse: true });
