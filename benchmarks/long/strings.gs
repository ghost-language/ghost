// One string of 600,000 letters: grown, read letter by letter, searched and replaced.
let text = "";
for (let i = 0; i < 300000; i++) { text += "ab"; }

let count = 0;
for (let i = 0; i < text.length(); i++) {
    if (text[i] == "a") { count++; }
}
for (let round = 0; round < 200; round++) {
    count += text.replace("ab", "xyz").length() % 7;
    count += text.toUpperCase().indexOf("ZZ");
}

console.log(count);
