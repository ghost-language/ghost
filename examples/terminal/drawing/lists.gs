// A list inside a list belongs to the item before it.
import { bullets } from "ghost:terminal";

console.log(bullets(["A", "B", "C", ["D", "E", "F"], "G"]));

// A list that is drawn already keeps its look inside of another.
console.log("\n" + bullets(["A", "B", "C\n" + bullets(["D", "E", "F"], { numbered: "roman" }), "G"]));
