// A 200 by 200 tile map read 15 times over: nested loops and list indexing.
width = 200
height = 200
tiles = []
for (i = 0; i < width * height; i++) { tiles.push(i % 3) }

walls = 0
for (pass = 0; pass < 15; pass++) {
	for (y = 0; y < height; y++) {
		for (x = 0; x < width; x++) {
			if (tiles[y * width + x] == 1) { walls = walls + 1 }
		}
	}
}

console.log(walls)
