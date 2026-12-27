let circles = [];
for (let i = 0; i < 250; i++)
    circles.push({ x: (i * 37) % 800, y: (i * 91) % 600, radius: 5 + (i % 10) });
let hits = 0;
for (let f = 0; f < 200; f++)
    for (let i = 0; i < circles.length; i++) {
        let a = circles[i];
        a.x = (a.x + 3) % 800;
        for (let j = i + 1; j < circles.length; j++) {
            let b = circles[j];
            let dx = a.x - b.x,
                dy = a.y - b.y,
                r = a.radius + b.radius;
            if (dx * dx + dy * dy < r * r) hits = hits + 1;
        }
    }
console.log(hits);
