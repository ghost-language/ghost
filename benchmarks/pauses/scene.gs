// 100,000 live nodes, each pointing at its parent, so every group is a cycle.
// Each frame moves 2,000 of them, makes 3,000 temporaries, and replaces 200.
class Node {
    constructor(parent, x) {
        this.parent = parent;
        this.x = x;
        this.vx = 1;
        this.children = null;
    }

    move() { this.x = this.x + this.vx; }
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

let groups = [];
for (let n = 0; n < 1000; n++) { groups.push(fill(99)); }
let sum = 0;

function frame(n) {
    for (let k = 0; k < 20; k++) {
        let group = groups[(n * 7 + k * 31) % 1000];
        for (let child in group.children) { child.move(); }
    }
    for (let t = 0; t < 3000; t++) {
        let v = new Vector(t, n);
        sum = sum + v.x - v.y;
    }
    groups[n % 1000] = fill(99);
    groups[(n * 3 + 1) % 1000] = fill(99);
}
