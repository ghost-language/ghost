for (let x = 0; x < 10; x = x + 1) {
    console.log(x);
}

let bob = ["b", "o", "b"];

for (let key, value in bob) {
    console.log(key);
    console.log(value);
}

let foobar = {
    "name": "Ghost",
    "type": "Language",
};

for (let key, value in foobar) {
    console.log(key);
    console.log(value);
}
