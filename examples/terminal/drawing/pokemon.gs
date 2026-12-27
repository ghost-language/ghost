// A table in which the kinds have colours and one row stands out.
import { table } from "ghost:terminal";
import { pokemon } from "../data/pokemon";

const bright = {
    Bug: "#d7ff87", Electric: "#fdff90", Fire: "#ff7698", Flying: "#ff87d7", Grass: "#75fbab",
    Ground: "#ff875f", Normal: "#929292", Poison: "#7d5afc", Water: "#00e2c7",
};
const dim = {
    Bug: "#97ad64", Electric: "#fcff5f", Fire: "#ba5f75", Flying: "#c97ab2", Grass: "#59b980",
    Ground: "#c77252", Normal: "#727272", Poison: "#634bd0", Water: "#439f8e",
};

console.log(table(pokemon.slice(0, 28), {
    columns: ["#", "NAME", "TYPE 1", "TYPE 2", "JAPANESE", "OFFICIAL ROM."],
    border: "square",
    borderColor: 238,
    style: (value, column, row) => {
        if (row == null) { return { color: 252, bold: true }; }
        if (pokemon[row][1] == "Pikachu") { return { color: "#01be85", background: "#00432f" }; }
        const isEven = row % 2 == 0;
        const colors = if (isEven) { dim; } else { bright; };
        const plain = if (isEven) { 245; } else { 252; };

        return { color: if (column.startsWith("TYPE") and value != null) { colors[value]; } else { plain; } };
    },
}));
