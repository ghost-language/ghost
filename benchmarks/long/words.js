let words = [];
for (let i = 0; i < 5000; i++) words.push("w" + ((i * 7919) % 1000).toString());
let text = words.join(" ");
let total = 0;
for (let r = 0; r < 100; r++) {
    let c = new Map();
    for (let w of text.split(" ")) c.set(w, (c.get(w) ?? 0) + 1);
    for (let [k, v] of c) total += v * k.length;
}
console.log(total);
