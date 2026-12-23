// 50,000 callbacks alive, and 1,000 made, called and swapped in each frame.
function make(n) {
	total = n
	return function(x) {
		total = total + x
		return total
	}
}

kept = []
for (i = 0; i < 50000; i++) { kept.push(make(i)) }
sum = 0

function frame(n) {
	for (k = 0; k < 1000; k++) {
		callback = make(k)
		sum = sum + callback(1) + callback(2)
		kept[(n * 31 + k) % 50000] = callback
	}
}
