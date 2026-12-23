import { Speaker } from "./animal";

export class Person implements Speaker {
    speak() {
        console.log("> A person says hello.");
    }
}
