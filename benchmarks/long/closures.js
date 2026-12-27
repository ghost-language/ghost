function counter() {
    let n = 0;
    return () => {
        n++;
        return n;
    };
}
let t = 0;
for (let i = 0; i < 100000; i++) {
    let c = counter();
    for (let j = 0; j < 20; j++) t += c();
}
console.log(t);
