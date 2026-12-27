// The Mandelbrot set: arithmetic with decimals, and nothing else.
let size = 400;
let inside = 0;
for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
        let cr = 2.0 * x / size - 1.5;
        let ci = 2.0 * y / size - 1.0;
        let zr = 0.0;
        let zi = 0.0;
        let i = 0;
        while (i < 100 and zr * zr + zi * zi < 4.0) {
            let next = zr * zr - zi * zi + cr;
            zi = 2.0 * zr * zi + ci;
            zr = next;
            i++;
        }
        if (i == 100) { inside++; }
    }
}

console.log(inside);
