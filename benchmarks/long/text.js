let t = 0;
for (let i = 0; i < 1000000; i++) {
    let s = `Score: ${i}`;
    let h = "HP " + (i % 100).toString() + "/100";
    t = t + s.length + h.length;
}
console.log(t);
