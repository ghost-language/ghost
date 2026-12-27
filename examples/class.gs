abstract class Beverage {
    static served = 0;

    constructor(readonly name, private volume = 250) {}

    prepare();

    get empty() { return this.volume == 0; }

    serve() {
        Beverage.served += 1;
        console.log(`${this.prepare()} and serving ${this}...`);

        return this;
    }

    drink(amount) {
        this.volume = this.volume > amount ? this.volume - amount : 0;

        return this;
    }

    toString() { return `${this.volume} ml of ${this.name}`; }
}

class Tea extends Beverage {
    prepare() { return "Steeping"; }
}

class Coffee extends Beverage {
    static espresso() { return new Coffee("espresso", 30); }

    prepare() { return "Grinding"; }
}

new Tea("green tea").serve().drink(100);

let coffee = Coffee.espresso().serve().drink(50);
console.log(coffee.empty, coffee is Coffee, Beverage.served);
