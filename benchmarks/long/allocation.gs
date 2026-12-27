// Five million short-lived objects.
class Point {
    constructor(x, y) {
        this.x = x;
        this.y = y;
    }
}

let total = 0;
for (let i = 0; i < 5000000; i++) {
    let point = new Point(i, 1);
    total = total + point.x + point.y;
}

console.log(total);
