// 100,000 functions that each keep a variable of their own.
function counter() {
    let count = 0;

    return () => {
        count++;

        return count;
    };
}

let total = 0;
for (let i = 0; i < 100000; i++) {
    let next = counter();
    for (let j = 0; j < 20; j++) { total += next(); }
}

console.log(total);
