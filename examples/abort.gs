import "ghost:ghost";

function abort() {
    ghost.abort("abort example failed");
}

console.log("hello");
console.log("world");

ghost.abort(null);

console.log(123);
console.log(456);

abort();

console.log("foo");
console.log("bar");
