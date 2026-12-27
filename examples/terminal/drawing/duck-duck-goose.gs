// Each item says which mark it has.
import { style, bullets } from "ghost:terminal";

const honk = style({ color: "#00d787" });

console.log(bullets(["Duck", "Duck", "Duck", "Goose", "Duck"], {
    marker: (name) => if (name == "Goose") { honk("Honk →"); } else { "      "; },
}));
