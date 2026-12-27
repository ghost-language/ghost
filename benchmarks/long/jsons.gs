// Two thousand records written as JSON and read again, sixty times.
import "ghost:json";

let items = [];
for (let i = 0; i < 2000; i++) {
    items.push({ id: i, name: `item ${i}`, price: i * 1.25, tags: ["a", "b"], on: true });
}

let total = 0;
for (let round = 0; round < 60; round++) {
    let text = json.encode({ items: items });
    total += text.length() + json.decode(text).items.length();
}

console.log(total);
