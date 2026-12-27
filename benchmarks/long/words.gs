// How often each word is in a text, a hundred times: splitting it, and maps with names.
let words = [];
for (let i = 0; i < 5000; i++) { words.push("w" + (i * 7919 % 1000).toString()); }
let text = words.join(" ");

let total = 0;
for (let round = 0; round < 100; round++) {
    let counts = {};
    for (let word in text.split(" ")) { counts[word] = (counts[word] ?? 0) + 1; }
    for (let word, count in counts) { total += count * word.length(); }
}

console.log(total);
