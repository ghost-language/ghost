// A guest book, laid out in the files that a bigger program would have as well:
//
//     ghost examples/web/main.gs

import { listen } from "ghost:http";
import "./routes/web";

const server = listen(3000);
console.log(`The guest book is open at ${server.url}`);
