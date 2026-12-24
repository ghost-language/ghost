import { Foo } from "foo";

class Lorem {
    use Foo;

    hello() {
        console.log("hello");
    }
}

let lorem = new Lorem();

lorem.hello();
lorem.bar();

console.log("done.");
