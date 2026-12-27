// A function says how each cell looks, from its value, its column and its row.
import { table } from "ghost:terminal";

const rows = [
    ["Chinese", "您好", "你好"],
    ["Japanese", "こんにちは", "やあ"],
    ["Arabic", "أهلين", "أهلا"],
    ["Russian", "Здравствуйте", "Привет"],
    ["Spanish", "Hola", "¿Qué tal?"],
    ["English", "You look absolutely fabulous.", "How's it going?"],
];

console.log(table(rows, {
    columns: ["LANGUAGE", "FORMAL", "INFORMAL"],
    border: "thick",
    borderColor: 99,
    style: (value, column, row) => {
        // The names of the columns have no row.
        if (row == null) { return { color: 99, bold: true, align: "center" }; }
        // Arabic is written from right to left.
        const isArabic = rows[row][0] == "Arabic" and column != "LANGUAGE";

        return {
            color: if (row % 2 == 0) { 245; } else { 241; },
            align: if (isArabic) { "right"; } else { "left"; },
        };
    },
}));
