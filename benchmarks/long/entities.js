class Entity {
    constructor(x, y, vx, vy) {
        this.x = x;
        this.y = y;
        this.vx = vx;
        this.vy = vy;
    }
    update(dt) {
        this.x = this.x + this.vx * dt;
        this.y = this.y + this.vy * dt;
        if (this.x > 800 || this.x < 0) this.vx = -this.vx;
        if (this.y > 600 || this.y < 0) this.vy = -this.vy;
    }
}
let e = [];
for (let i = 0; i < 1000; i++) e.push(new Entity(i % 800, i % 600, (i % 7) * 10.5, (i % 5) * 9.5));
for (let f = 0; f < 4000; f++) for (let x of e) x.update(0.016);
console.log(Math.floor(e[10].x * 1000));
