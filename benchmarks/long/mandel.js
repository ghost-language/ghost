let n = 400,
    ins = 0;
for (let y = 0; y < n; y++)
    for (let x = 0; x < n; x++) {
        let cr = (2 * x) / n - 1.5,
            ci = (2 * y) / n - 1,
            zr = 0,
            zi = 0,
            i = 0;
        while (i < 100 && zr * zr + zi * zi < 4) {
            let t = zr * zr - zi * zi + cr;
            zi = 2 * zr * zi + ci;
            zr = t;
            i++;
        }
        if (i == 100) ins++;
    }
console.log(ins);
