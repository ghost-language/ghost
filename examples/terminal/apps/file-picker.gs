// Looks for a file with one of a few endings.
import { FilePicker, run } from "ghost:terminal";

console.log("Pick a file:");
const file = await run(new FilePicker({ folder: "..", endings: [".gs", ".md"], height: 8 }));
console.log(if (file == null) { "Nothing was picked."; } else { `You selected: ${file}`; });
