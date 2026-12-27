let items = [];
for (let i = 0; i < 2000; i++)
    items.push({ id: i, name: `item ${i}`, price: i * 1.25, tags: ["a", "b"], on: true });
let total = 0;
for (let r = 0; r < 60; r++) {
    let t = JSON.stringify({ items });
    total += t.length + JSON.parse(t).items.length;
}
console.log(total);
