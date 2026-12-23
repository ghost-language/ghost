export interface Speaker { speak(); }

export abstract class Animal implements Speaker {
    constructor(readonly name) { }

    sound();

    speak() {
        console.log(`> ${this} says ${this.sound()}.`);
    }

    toString() { return this.name; }
}

export class Lion extends Animal {
    sound() { return "roar"; }
}

export class Parrot extends Animal {
    private words = [];

    hear(word) {
        this.words.push(word);
    }

    sound() {
        return this.words.length() == 0 ? "nothing" : this.words.last();
    }
}
