// A list can be numbered as the Romans did.
import { bullets, style } from "ghost:terminal";

const vendors = ["Glossier", "Claire’s Boutique", "Nyx", "Mac", "Milk"];
const pink = style({ color: 212 });

console.log(bullets(vendors.map(pink), { numbered: "roman", color: 99 }));
