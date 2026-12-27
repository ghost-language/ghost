// A table that is as wide as the terminal, whatever happens to that.
import "ghost:terminal";
import { App, run, table } from "ghost:terminal";
import { pokemon } from "../data/pokemon";

const colors = {
    Bug: "#d7ff87", Electric: "#fdff90", Fire: "#ff7698", Flying: "#ff87d7", Grass: "#75fbab",
    Ground: "#ff875f", Normal: "#929292", Poison: "#7d5afc", Water: "#00e2c7",
};

class Resize extends App {
    key(key) { if (key == "q" or key == "escape") { this.quit(); } }

    view() {
        return table(pokemon, {
            columns: ["#", "NAME", "TYPE 1", "TYPE 2", "JAPANESE", "OFFICIAL ROM."],
            border: "thick",
            borderColor: 238,
            width: terminal.width,
            fill: true,
            style: (value, column, row) => {
                if (row == null) { return { color: 252, bold: true }; }
                if (pokemon[row][1] == "Pikachu") { return { color: "#01be85", background: "#00432f" }; }
                if (column.startsWith("TYPE") and value != null) { return { color: colors[value] }; }

                return { color: if (row % 2 == 0) { 245; } else { 252; } };
            },
        });
    }
}

await run(new Resize(), { fullScreen: true });
