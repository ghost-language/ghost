function sieve(n) {
    let f = [];
    for (let i = 0; i <= n; i++) f.push(true);
    let c = 0;
    for (let i = 2; i <= n; i++)
        if (f[i]) {
            c++;
            for (let j = i * i; j <= n; j += i) f[j] = false;
        }
    return c;
}
let t = 0;
for (let r = 0; r < 10; r++) t += sieve(500000);
console.log(t);
