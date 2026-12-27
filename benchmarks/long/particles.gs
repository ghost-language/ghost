// A particle system: 25 objects born and 25 dropped on each of 6,000 frames,
// with around a thousand alive at a time.
class Particle {
    constructor(x, y, vx, vy, life) {
        this.x = x;
        this.y = y;
        this.vx = vx;
        this.vy = vy;
        this.life = life;
    }

    update() {
        this.vy = this.vy + 1;
        this.x = this.x + this.vx;
        this.y = this.y + this.vy;
        this.life = this.life - 1;
    }
}

let seed = 1;

function random(limit) {
    seed = (seed * 1103 + 12345) % 65536;

    return seed % limit;
}

let particles = [];
let checksum = 0;

for (let frame = 0; frame < 6000; frame++) {
    for (let i = 0; i < 25; i++) {
        particles.push(new Particle(400, 300, random(9) - 4, 0 - random(20), 30 + random(20)));
    }

    let alive = [];
    for (let particle in particles) {
        particle.update();
        if (particle.life > 0) { alive.push(particle); }
    }
    particles = alive;

    for (let particle in particles) { checksum = (checksum + particle.x + particle.y) % 1000003; }
}

console.log(particles.length(), checksum);
