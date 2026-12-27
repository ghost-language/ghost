// A thousand objects updated for 4,000 frames: method calls and field access.
import "ghost:math";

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
        if (this.x > 800 or this.x < 0) { this.vx = -this.vx; }
        if (this.y > 600 or this.y < 0) { this.vy = -this.vy; }
    }
}

let entities = [];
for (let i = 0; i < 1000; i++) {
    entities.push(new Entity(i % 800, i % 600, (i % 7) * 10.5, (i % 5) * 9.5));
}

for (let frame = 0; frame < 4000; frame++) {
    for (let entity in entities) { entity.update(0.016); }
}

console.log(math.floor(entities[10].x * 1000));
