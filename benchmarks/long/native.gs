// Ten million calls into the standard library.
import "ghost:math";

let total = 0;
for (let i = 0; i < 10000000; i++) { total = total + math.sin(i * 0.01); }

console.log(math.floor(total * 1000));
