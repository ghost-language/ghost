class P {
    constructor(x, y, vx, vy, l) {
        this.x = x;
        this.y = y;
        this.vx = vx;
        this.vy = vy;
        this.life = l;
    }
    update() {
        this.vy = this.vy + 1;
        this.x = this.x + this.vx;
        this.y = this.y + this.vy;
        this.life = this.life - 1;
    }
}
let seed = 1;
function random(l) {
    seed = (seed * 1103 + 12345) % 65536;
    return seed % l;
}
let ps = [],
    c = 0;
for (let f = 0; f < 6000; f++) {
    for (let i = 0; i < 25; i++)
        ps.push(new P(400, 300, random(9) - 4, 0 - random(20), 30 + random(20)));
    let a = [];
    for (let p of ps) {
        p.update();
        if (p.life > 0) a.push(p);
    }
    ps = a;
    for (let p of ps) c = (c + p.x + p.y) % 1000003;
}
console.log(ps.length, c);
