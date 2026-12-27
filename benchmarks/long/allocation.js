class Point {
    constructor(x, y) {
        this.x = x;
        this.y = y;
    }
}
let total = 0;
for (let i = 0; i < 5000000; i++) {
    let p = new Point(i, 1);
    total = total + p.x + p.y;
}
console.log(total);
