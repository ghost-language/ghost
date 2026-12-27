let list = [];
for (let i = 0; i < 1000; i++) list.push(i);
let total = 0;
for (let r = 0; r < 1500; r++)
    total += list
        .map((x) => x * 2 + r)
        .filter((x) => x % 3 == 0)
        .reduce((a, b) => a + b, 0);
console.log(total);
