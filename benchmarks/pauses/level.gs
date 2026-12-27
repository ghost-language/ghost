// 100,000 nodes, all dropped on frame 200: changing level.
class Node {
    constructor(parent, x) {
        this.parent = parent;
        this.x = x;
        this.children = null;
    }
}

class Vector {
    constructor(x, y) {
        this.x = x;
        this.y = y;
    }
}

function fill(count) {
    let group = new Node(null, 0);
    group.children = [];
    for (let i = 0; i < count; i++) { group.children.push(new Node(group, i)); }

    return group;
}

let world = [];
for (let n = 0; n < 1000; n++) { world.push(fill(99)); }
let sum = 0;

function frame(n) {
    if (n == 200) { world = null; }
    for (let t = 0; t < 1000; t++) {
        let v = new Vector(t, n);
        sum = sum + v.x - v.y;
    }
}
