function foobar(x = "foo", y = "bar") {
    console.log("foobar function called");
    console.log(x == "foo");

    if (x == "foo") {
        console.log("x == foo");

        return;
    }

    console.log(x);
    console.log(y);
}

let result = foobar();

console.log(result);
