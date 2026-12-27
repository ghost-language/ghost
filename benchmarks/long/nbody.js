class Body {
    constructor(x, y, z, vx, vy, vz, m) {
        this.x = x;
        this.y = y;
        this.z = z;
        this.vx = vx;
        this.vy = vy;
        this.vz = vz;
        this.mass = m;
    }
}
const D = 365.24,
    M = 39.47841760435743;
let bodies = [
    new Body(0, 0, 0, 0, 0, 0, M),
    new Body(
        4.8414314424647209,
        -1.16032004402742839,
        -0.103622044471123109,
        0.00166007664274403694 * D,
        0.00769901118419740425 * D,
        -0.0000690460016972063023 * D,
        0.000954791938424326609 * M,
    ),
    new Body(
        8.34336671824457987,
        4.12479856412430479,
        -0.403523417114151186,
        -0.00276742510726862411 * D,
        0.00499852801234917238 * D,
        0.0000230417297573763929 * D,
        0.000285885980666130812 * M,
    ),
    new Body(
        12.894369562139131,
        -15.1111514016986312,
        -0.223307578892655734,
        0.00296460137564761618 * D,
        0.0023784717395948095 * D,
        -0.0000296589568540237556 * D,
        0.0000436624404335156298 * M,
    ),
    new Body(
        15.3796971148509165,
        -25.9193146099879641,
        0.179258772950371181,
        0.00268067772490389322 * D,
        0.00162824170038242295 * D,
        -0.000095159225451971587 * D,
        0.0000515138902046611451 * M,
    ),
];
function advance(bodies, dt) {
    let n = bodies.length;
    for (let i = 0; i < n; i++) {
        let a = bodies[i];
        for (let j = i + 1; j < n; j++) {
            let b = bodies[j];
            let dx = a.x - b.x,
                dy = a.y - b.y,
                dz = a.z - b.z;
            let d = dx * dx + dy * dy + dz * dz;
            let mag = dt / (d * Math.sqrt(d));
            a.vx -= dx * b.mass * mag;
            a.vy -= dy * b.mass * mag;
            a.vz -= dz * b.mass * mag;
            b.vx += dx * a.mass * mag;
            b.vy += dy * a.mass * mag;
            b.vz += dz * a.mass * mag;
        }
    }
    for (let i = 0; i < n; i++) {
        let b = bodies[i];
        b.x += dt * b.vx;
        b.y += dt * b.vy;
        b.z += dt * b.vz;
    }
}
for (let i = 0; i < 200000; i++) advance(bodies, 0.01);
console.log(Math.floor(bodies[0].x * 1000000000));
