// A table with lines between its rows makes a board.
import { column, row, style, table } from "ghost:terminal";

const board = [
    ["♜", "♞", "♝", "♛", "♚", "♝", "♞", "♜"],
    ["♟", "♟", "♟", "♟", "♟", "♟", "♟", "♟"],
    [" ", " ", " ", " ", " ", " ", " ", " "],
    [" ", " ", " ", " ", " ", " ", " ", " "],
    [" ", " ", " ", " ", " ", " ", " ", " "],
    [" ", " ", " ", " ", " ", " ", " ", " "],
    ["♙", "♙", "♙", "♙", "♙", "♙", "♙", "♙"],
    ["♖", "♘", "♗", "♕", "♔", "♗", "♘", "♖"],
];

const label = style({ color: 241 });
const ranks = label(["8", "7", "6", "5", "4", "3", "2", "1"].join("\n\n"));
const files = label("  " + ["A", "B", "C", "D", "E", "F", "G", "H"].join("   ") + "  ");

console.log(column([
    row([ranks, table(board, { border: "square", lines: true })], { gap: 1, align: "center" }),
    files,
], { align: "right" }));
