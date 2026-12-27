// A 200 by 200 tile map read 300 times over: nested loops and list indexing.
let width = 200;
let height = 200;
let tiles = [];
for (let i = 0; i < width * height; i++) { tiles.push(i % 3); }

let walls = 0;
for (let pass = 0; pass < 300; pass++) {
    for (let y = 0; y < height; y++) {
        for (let x = 0; x < width; x++) {
            if (tiles[y * width + x] == 1) { walls = walls + 1; }
        }
    }
}

console.log(walls);
