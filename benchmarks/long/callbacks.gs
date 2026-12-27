// Three and a half million small functions, each called by a method of a list.
let list = [];
for (let i = 0; i < 1000; i++) { list.push(i); }

let total = 0;
for (let round = 0; round < 1500; round++) {
    total += list
        .map(x => x * 2 + round)
        .filter(x => x % 3 == 0)
        .reduce((a, b) => a + b, 0);
}

console.log(total);
