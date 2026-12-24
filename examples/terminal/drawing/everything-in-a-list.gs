// Whatever is drawn is a string, so a list can hold lists, boxes and tables.
import { blend, bullets, isDark, style, table } from "ghost:terminal";

const [purple, pink] = [99, 212];
const faint = style({ dim: true });
const colors = blend(["#f25d94", "#643aff"], 5);

const tick = style({ color: if (isDark) { "#73f59f"; } else { "#43bf6d"; } });
const gone = style({ strike: true, color: if (isDark) { "#696969"; } else { "#969b86"; } });

// A list in which some items are done.
function checklist(names, done) {
    return bullets(names.map((name) => if (done.contains(name)) { gone(name); } else { name; }), {
        marker: (name) => if (done.some((other) => name == gone(other))) { tick("✓"); } else { "•"; },
    });
}

const labels = colors.slice(0, 4).map((color, place) => {
    return style({
        italic: true,
        color: "#fff7db",
        background: color,
        width: 16,
        padding: { left: place + 2 },
    })("Lip Gloss");
});

const history = "Medieval quince preserves, which went by the French name cotignac, produced in a " +
    "clear version and a fruit pulp version, began to lose their medieval seasoning of spices in " +
    "the 16th century.";

const story = style({
    bold: true,
    color: "#fafafa",
    background: "#7d56f4",
    align: "center",
    padding: [1, 3],
    margin: { bottom: 1 },
    width: 40,
})(history);

const amounts = table([["Apple", 6], ["Banana", 10], ["Orange", 2], ["Strawberry", 12]], {
    columns: ["ITEM", "QUANTITY"],
    borderColor: purple,
    style: (value, column, row) => if (row == null) { { align: "center" }; } else { { dim: true }; },
});

const emperors = bullets(["Augustus", "Tiberius", "Caligula", "Claudius", "Nero"], { numbered: "roman" });

const inner = bullets([
    `Emperors: Julio-Claudian dynasty\n\n${emperors}\n`,
    story,
    amounts,
    `Documents\n${faint("Foo Document, 1 day ago\nBar Document, 2 days ago")}`,
    "EOF",
], { color: colors[3] });

const gloss = bullets([
    ...labels,
    `Style definitions for nice terminal layouts\n${faint("─────")}`,
    "From Charm",
    `https://github.com/charmbracelet/lipgloss\n${inner}`,
    "See ya later",
], { marker: "-", color: purple });

const vendors = checklist(["Glossier", "Claire’s Boutique", "Nyx", "Mac", "Milk"], ["Claire’s Boutique", "Nyx", "Milk"]);
const fruits = checklist(["Grapefruit", "Yuzu", "Citron", "Kumquat", "Pomelo"], ["Yuzu", "Citron", "Pomelo"]);

console.log(bullets([
    "Lip Gloss",
    "Blush",
    "Eye Shadow",
    "Mascara",
    "Foundation\n" + bullets([
        `Citrus Fruits to Try\n${fruits}`,
        `Actual Lip Gloss Vendors\n${vendors}\n${gloss}`,
        "List",
    ], { color: pink }),
    "xoxo, Charm_™",
], { color: purple }));
