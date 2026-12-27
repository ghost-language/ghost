let w = 200,
    h = 200,
    t = [];
for (let i = 0; i < w * h; i++) t.push(i % 3);
let n = 0;
for (let p = 0; p < 300; p++)
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if (t[y * w + x] == 1) n = n + 1;
console.log(n);
