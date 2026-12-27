// 50,000 callbacks alive, and 1,000 made, called and swapped in each frame.
function make(n) {
    let total = n;

    return function(x) {
        total = total + x;

        return total;
    };
}

let kept = [];
for (let i = 0; i < 50000; i++) { kept.push(make(i)); }
let sum = 0;

function frame(n) {
    for (let k = 0; k < 1000; k++) {
        let callback = make(k);
        sum = sum + callback(1) + callback(2);
        kept[(n * 31 + k) % 50000] = callback;
    }
}
