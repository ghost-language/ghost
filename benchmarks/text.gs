// The strings a heads-up display builds: 200,000 short labels.
let total = 0;
for (let i = 0; i < 100000; i++) {
    let score = `Score: ${i}`;
    let health = "HP " + (i % 100).toString() + "/100";
    total = total + score.length() + health.length();
}

console.log(total);
