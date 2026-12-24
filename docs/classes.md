# Classes

A class describes a kind of thing: what each one knows, and what it can do.

```ghost
class Lamp {
    on = false;

    toggle() {
        this.on = !this.on;
    }
}

let lamp = new Lamp();
lamp.toggle();
console.log(lamp.on); // true
```

`new` makes an *instance*. In a method, `this` is the instance it was called on.

## Fields

A field declared in the class gets its value anew for every instance, so two of them
never share a list by accident. Without a value it starts as `null`.

```ghost
class Backpack {
    owner;
    items = [];
}

let mine = new Backpack();
mine.items.push("map");
console.log(mine.items, new Backpack().items, mine.owner); // ["map"] [] null
```

An instance has the fields its class declares and no others. A name that is spelled
wrong is an error, and not a new field:

```ghost
class Backpack { items = []; }

let mine = new Backpack();
mine.itmes = ["map"]; // property error: class `Backpack` has no property `itmes`
```

When the names are only known while the program runs, use a map.

A field can also say what it holds, as in `items: list = [];`. See [Types](types.md).

## The constructor

`constructor` runs when an instance is made. What it assigns to `this` is a field too.

```ghost
class Point {
    constructor(x, y = 0) {
        this.x = x;
        this.y = y;
    }
}

let point = new Point(3);
console.log(point.x, point.y); // 3 0
```

That is so common that there is a shorter way. A parameter marked `public`, `private`
or `readonly` is a field, and is set before the body runs:

```ghost
class Point {
    constructor(public x, public y = 0) {}
}

console.log(new Point(3).x); // 3
```

## Private and readonly

Every member can be used by everyone, unless it says otherwise.

- `private`: only the code of this class can use it.
- `readonly`: it gets its value while the instance is made, and keeps it.

```ghost
class Account {
    private balance = 0;

    constructor(readonly owner) {}

    deposit(amount) {
        if (amount > 0) { this.balance += amount; }
    }

    isRicherThan(other) { return this.balance > other.balance; }
}

let ada = new Account("Ada");
ada.deposit(50);
console.log(ada.owner, ada.isRicherThan(new Account("Bob"))); // Ada true

ada.balance = 1000; // property error: `balance` is private to `Account`
```

`public` can be written as well, and means what is already so.

## Getters and setters

A getter runs when a property is read, and a setter when it is assigned. From the
outside they look like a field.

```ghost
class Temperature {
    constructor(public celsius) {}

    get fahrenheit() { return this.celsius * 9 / 5 + 32; }
    set fahrenheit(value) { this.celsius = (value - 32) * 5 / 9; }
}

let oven = new Temperature(100);
console.log(oven.fahrenheit); // 212
oven.fahrenheit = 32;
console.log(oven.celsius); // 0
```

A field can become a getter later without changing the code that uses it.

## Static members

`static` members belong to the class, and not to each instance.

```ghost
class Color {
    static black = new Color(0, 0, 0);

    static gray(level) { return new Color(level, level, level); }

    constructor(readonly red, readonly green, readonly blue) {}
}

console.log(Color.gray(128).red, Color.black.blue); // 128 0
```

In a static method `this` is the class.

## Extending a class

A class that extends another has everything the other has, and can replace methods.
`super.name()` is the version it replaced, and `super()` is the parent's constructor.

```ghost
class Animal {
    constructor(readonly name) {}

    speak() { return "..."; }
}

class Dog extends Animal {
    constructor(name, private tricks) {
        super(name);
    }

    speak() { return super.speak() + " woof"; }
}

console.log(new Dog("Rex", 3).name, new Dog("Rex", 3).speak()); // Rex ... woof
```

A class without a constructor uses the one it inherits. Private members stay with the
class that declares them, so a subclass can't use them.

## Abstract classes

An abstract class is there to be extended. It can leave out the body of a method, which
its subclasses then have to write. `new` does not work on it.

```ghost
abstract class Shape {
    area();

    describe() { return `It covers ${this.area()}.`; }
}

class Square extends Shape {
    constructor(private side) {}

    area() { return this.side * this.side; }
}

console.log(new Square(3).describe()); // It covers 9.
```

Forgetting one is reported where the class is declared, and not when somebody calls it:

```ghost
abstract class Shape { area(); }

class Circle extends Shape {} // type error: class `Circle` leaves out `area()` from `Shape`
```

## Interfaces

An interface lists what something can do, and says nothing about how. A class can
implement several.

```ghost
interface Drawable { draw(canvas); }
interface Clickable { click(x, y); }

class Button implements Drawable, Clickable {
    draw(canvas) { console.log("drawn on", canvas); }
    click(x, y) { console.log("clicked at", x, y); }
}

new Button().click(4, 2); // clicked at 4 2
```

A method may take fewer arguments than the interface names, and more if they have a
value to start with. An interface can extend others.

## Traits

A trait is a set of members for classes that have nothing else in common. A class takes
them in with `use`.

```ghost
trait Loud {
    speak(); // whoever uses this has to have it

    shout() { return this.speak().toUpperCase() + "!"; }
}

class Dog {
    use Loud;

    speak() { return "woof"; }
}

console.log(new Dog().shout()); // WOOF!
```

If the class and a trait have a method of the same name, the class goes first. Of two
traits it is the one named first.

## What is it?

`is` asks whether a value is an instance of a class, or of a class that extends it,
implements it or uses it.

```ghost
interface Drawable { draw(); }
class Shape {}
class Circle extends Shape implements Drawable { draw() {} }

let thing = new Circle();
console.log(thing is Circle, thing is Shape, thing is Drawable, 5 is Shape);
// true true true false

if (!(thing is Shape)) { console.log("something else"); }
```

A `switch` can choose by type in the same way. It takes the first `case` that is true:

```ghost
class Circle { constructor(readonly radius) {} }
class Square { constructor(readonly side) {} }

let area = shape => switch (shape) {
    case is Circle { 3 * shape.radius * shape.radius }
    case is Square { shape.side * shape.side }
    default { 0 }
};

console.log(area(new Square(4)), area(new Circle(1)), area("a line")); // 16 3 0
```

## Showing an instance

A class with a `toString()` decides how its instances look when they are printed, put in
a template or joined.

```ghost
class Point {
    constructor(public x, public y) {}

    toString() { return `(${this.x}, ${this.y})`; }
}

let point = new Point(1, 2);
console.log(point);            // (1, 2)
console.log([point, point]);   // [(1, 2), (1, 2)]
console.log(`Go to ${point}`); // Go to (1, 2)
```

## Sharing classes between files

`export` lets other files import a class, an interface or a trait. `private` is about
the class and `export` about the file, so neither changes the other.

```ghost
// shapes.gs
export interface Drawable { draw(canvas); }
export class Circle implements Drawable { draw(canvas) {} }
```

```ghost
// main.gs
import { Circle } from "./shapes";

let circle = new Circle();
```
