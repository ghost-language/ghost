// Lists of 20,000, sorted by a function that compares, and as numbers.
let seed = 1;

function next() {
    seed = seed * 16807 % 2147483647;

    return seed;
}

let sum = 0;
for (let round = 0; round < 20; round++) {
    let list = [];
    for (let i = 0; i < 20000; i++) { list.push({ key: next() % 100000 }); }
    let sorted = list.sort((a, b) => a.key - b.key);
    sum += sorted[100].key + sorted[19999].key;
    sum += list.map(it => it.key).sort()[5000];
}

console.log(sum);
