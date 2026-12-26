// The example of Lip Gloss, https://github.com/charmbracelet/lipgloss, with `ghost:terminal`.

import { blend, borders, column, gradient, measure, row, style } from "ghost:terminal";

const wide = 96;

const subtle = "#383838";
const highlight = "#7d56f4";
const special = "#73f59f";
const cream = "#fff7db";

const quiet = style({ color: subtle });
const link = style({ color: special });

// Tabs

const tab = {
    border: { ...borders.rounded, bottomLeft: "┴", bottomRight: "┴" },
    borderColor: highlight,
    padding: [0, 1],
};
const open = { ...tab, border: { ...borders.rounded, bottom: " ", bottomLeft: "┘", bottomRight: "└" } };
const line = style({ border: { bottom: "─" }, borderColor: highlight });

function tabs(names, chosen) {
    const all = row(names.map((name) => style(if (name == chosen) { open; } else { tab; })(name)));
    return row([line(" "), all, line(" ".repeat(wide - measure(all) - 1))], { align: "bottom" });
}

// Title

const corners = { top: ["#f25d94", "#edff82"], bottom: ["#643aff", "#14f9d5"] };

// A list of colours for each line, from four corners to what is between them.
function grid(columns, lines) {
    const left = blend([corners.top[0], corners.bottom[0]], lines);
    const right = blend([corners.top[1], corners.bottom[1]], lines);
    return left.map((color, place) => blend([color, right[place]], columns));
}

const title = column(grid(2, 5).map((colors, place) => {
    const step = style({ color: cream, background: colors[0], italic: true, padding: [0, 1], margin: { left: place * 2 } });
    return step("Lip Gloss");
}));

const about = column([
    "Style Definitions for Nice Terminal Layouts",
    style({ border: { top: "─" }, borderColor: subtle })(
        `From Charm ${quiet("•")} ${link("https://github.com/charmbracelet/lipgloss")}`,
    ),
]);

// Dialog

const button = { color: cream, background: "#888b7e", padding: [0, 3] };
const yes = style({ ...button, background: "#f25d94", underline: true });
const maybe = style(button);

const question = style({ width: 50, align: "center" })(
    gradient("Are you sure you want to eat marmalade?", ["#f25d94", "#edff82"]),
);
const dialog = style({ border: "rounded", borderColor: "#874bfd", padding: [1, 0] })(
    column([question, row([yes("Yes"), maybe("Maybe")], { gap: 2 })], { align: "center", gap: 1 }),
);
const place = style({ width: wide, height: 9, align: "center", vertical: "center", fill: "猫咪", fillColor: subtle });

// Lists

const heading = style({ border: { bottom: "─" }, borderColor: subtle });
const list = style({ border: { right: "│" }, borderColor: subtle, width: 32, height: 8, margin: { right: 2 } });
const done = style({ color: "#696969", strike: true });

function item(name, isDone = false) {
    return if (isDone) { `${link("✓")} ${done(name)}`; } else { `  ${name}`; };
}

const fruits = list(column([
    heading("Citrus Fruits to Try"),
    item("Grapefruit", true),
    item("Yuzu", true),
    item("Citron"),
    item("Kumquat"),
    item("Pomelo"),
]));

const vendors = list(column([
    heading("Actual Lip Gloss Vendors"),
    item("Glossier"),
    item("Claire‘s Boutique"),
    item("Nyx", true),
    item("Mac"),
    item("Milk", true),
]));

const colors = column(grid(14, 8).map((line) => row(line.map((color) => style({ background: color })("  ")))));

// History

const history = { color: "#fafafa", background: highlight, padding: [1, 2], width: 30, height: 19 };

const romans = "The Romans learned from the Greeks that quinces slowly cooked with honey would “set” when cool. The Apicius gives a recipe for preserving whole quinces, stems and leaves attached, in a bath of honey diluted with defrutum: Roman marmalade. Preserves of quince and lemon appear (along with rose, apple, plum and pear) in the Book of ceremonies of the Byzantine Emperor Constantine VII Porphyrogennetos.";
const medieval = "Medieval quince preserves, which went by the French name cotignac, produced in a clear version and a fruit pulp version, began to lose their medieval seasoning of spices in the 16th century. In the 17th century, La Varenne provided recipes for both thick and clear cotignac.";
const henry = "In 1524, Henry VIII, King of England, received a “box of marmalade” from Mr. Hull of Exeter. This was probably marmelada, a solid quince paste from Portugal, still made and sold in southern Europe today. It became a favourite treat of Anne Boleyn and her ladies in waiting.";

// Status

const nugget = { color: "#fffdf5", padding: [0, 1] };
const status = style({ ...nugget, background: "#ff5f87" })("STATUS");
const encoding = style({ ...nugget, background: "#a550df" })("UTF-8");
const cake = style({ ...nugget, background: "#6124df" })("🍥 Fish Cake");
const rest = wide - measure(row([status, encoding, cake]));
const mood = style({ color: "#c1c6b2", background: "#353533", padding: [0, 1], width: rest })("Ravishing");

const page = style({ padding: [1, 2] });

console.log(page(column([
    tabs(["Lip Gloss", "Blush", "Eye Shadow", "Mascara", "Foundation"], "Lip Gloss"),
    row([title, about], { gap: 5, align: "center" }),
    place(dialog),
    row([fruits, vendors, colors]),
    row([
        style({ ...history, align: "right" })(romans),
        style({ ...history, align: "center" })(medieval),
        style(history)(henry),
    ], { gap: 3 }),
    row([status, mood, encoding, cake]),
], { gap: 1 })));
