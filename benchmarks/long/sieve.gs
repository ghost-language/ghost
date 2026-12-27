// All prime numbers up to half a million, ten times: a long list that is read and written.
function sieve(most) {
    let isPrime = [];
    for (let i = 0; i <= most; i++) { isPrime.push(true); }
    let count = 0;
    for (let i = 2; i <= most; i++) {
        if (isPrime[i]) {
            count++;
            for (let j = i * i; j <= most; j += i) { isPrime[j] = false; }
        }
    }

    return count;
}

let total = 0;
for (let round = 0; round < 10; round++) { total += sieve(500000); }

console.log(total);
