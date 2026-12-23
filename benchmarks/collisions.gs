// 250 circles tested against each other on each of 10 frames, the way a small
// game does it before it needs anything cleverer.
circles = []
for (i = 0; i < 250; i++) {
	circles.push({x: (i * 37) % 800, y: (i * 91) % 600, radius: 5 + i % 10})
}

hits = 0
for (frame = 0; frame < 10; frame++) {
	for (i = 0; i < circles.length(); i++) {
		a = circles[i]
		a.x = (a.x + 3) % 800
		for (j = i + 1; j < circles.length(); j++) {
			b = circles[j]
			dx = a.x - b.x
			dy = a.y - b.y
			reach = a.radius + b.radius
			if (dx * dx + dy * dy < reach * reach) { hits = hits + 1 }
		}
	}
}

console.log(hits)
