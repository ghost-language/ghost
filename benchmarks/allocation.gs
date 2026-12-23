// Half a million short-lived objects.
class Point {
	constructor(x, y) {
		this.x = x
		this.y = y
	}
}

total = 0
for (i = 0; i < 500000; i++) {
	point = new Point(i, 1)
	total = total + point.x + point.y
}

console.log(total)
