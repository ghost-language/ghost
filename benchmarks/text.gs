// The strings a heads-up display builds: 200,000 short labels.
total = 0
for (i = 0; i < 100000; i++) {
	score = `Score: ${i}`
	health = "HP " + (i % 100).toString() + "/100"
	total = total + score.length() + health.length()
}

console.log(total)
