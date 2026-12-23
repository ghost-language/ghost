// One list of 100,000 objects, edited while it is being collected.
class Point {
	constructor(x) { this.x = x }
}

points = []
for (i = 0; i < 100000; i++) { points.push(new Point(i)) }

function frame(n) {
	for (k = 0; k < 500; k++) { points[(n * 997 + k * 13) % 100000] = new Point(k) }
	last = points.pop()
	points.push(last)
	early = points.removeAt(5)
	points.push(early)
}
