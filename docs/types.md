# Types

A type says what a value has to be. Write one after a parameter, after a field, or after the
brackets of a function for what it gives back:

```ghost
class Enemy {
    health: number = 100;

    hit(damage: number): boolean {
        this.health -= damage;

        return this.health <= 0;
    }
}

const enemy = new Enemy();
console.log(enemy.hit(30)); // false
enemy.hit("70");            // type error: `Enemy.hit()` expects `damage` to be a number
```

The report points at the call that passed the wrong value, and says where the type is:

```
type error: `Enemy.hit()` expects `damage` to be a number, got a string
  --> main.gs:12:7
   |
12 | enemy.hit("70");            // type error: `Enemy.hit()` expects `damage` to be a number
   |       ^^^
   |
   = `damage` is declared at main.gs:4:17
   = help: `toNumber()` makes a number of "70"
```

Types are optional, one by one. What has none takes any value, so you can add them where they
help: at the edges of a class, or where a mistake is hard to find.

## What a type can be

| Type | Takes |
|---|---|
| `number`, `string`, `boolean` | the values that `type()` calls that |
| `list`, `map`, `function` | the same |
| `date`, `duration` | what `ghost:date` makes |
| `Set`, `Bytes`, `Pattern` | what `new Set()` and the others make |
| `Enemy` | an instance of the class `Enemy`, or of one that extends it |
| `Drawable` | an instance of a class that uses the trait, or implements the interface |
| `State` | a case of the enum `State` |
| `null` | only `null`, for a function that gives nothing back |

`|` allows several, and a `?` at the end allows `null` too:

```ghost
function label(value: number | string, unit: string?): string {
    return unit == null ? `${value}` : `${value} ${unit}`;
}

console.log(label(3, "km"), label("far", null)); // 3 km far
```

Without the `?`, `null` is as wrong as any other value. That holds for the default too: write
`unit: string? = null`.

Nothing is converted. `"70"` is a string, even where a number is wanted. A type also can't say
what is in a list or a map. Where that matters, a class says it better.

## Fields

A field keeps its type for as long as the instance lives:

```ghost
class Tower {
    range: number = 3;
    target: string? = null;
}

const tower = new Tower();
tower.range = 4.5;
tower.target = "dragon";
tower.range = "far"; // type error: `range` has to be a number, got a string
```

One that can't be `null` needs a value to begin with. Give it one, or set it in the constructor:

```ghost
class Player {
    name: string;
    level: number = 1;

    constructor(name: string) { this.name = name; }
}

console.log(new Player("Ada").name); // Ada
```

Parameters that become fields take their type with them, as in
`constructor(private name: string) {}`.

## Every argument of the rest

The type of `...rest` is that of each argument, not of the list:

```ghost
function total(...numbers: number): number {
    return numbers.reduce((sum, n) => sum + n, 0);
}

console.log(total(1, 2, 3)); // 6
```

## Classes that build on others

A class has to keep what its parent and its interfaces promise. A method may take more than
that and give back less, but not the other way round:

```ghost
interface Shape {
    grow(by: number): Shape;
}

class Circle implements Shape {
    size = 1;

    // Takes strings as well, and always gives back a circle.
    grow(by: number | string): Circle {
        this.size += type(by) == "string" ? by.toNumber() : by;

        return this;
    }
}

console.log(new Circle().grow("2").size); // 3
```

## No types for variables

`let` and `const` have none, because their value is right there. `ghost check` knows what it
is anyway.

## Finding mistakes without running

[`ghost check`](checking.md) uses types to find mistakes in code that has not run yet. In this
program it finds both, although nothing calls `aim()`:

```ghost
class Enemy {
    health: number = 100;
}

function aim(at: Enemy): number {
    return at.helth;
}

function start(): null {
    aim("dragon");
}
```

```
property error: class `Enemy` has no property `helth`
 --> main.gs:6:15
  |
6 |     return at.helth;
  |               ^^^^^
  |
  = help: did you mean `health`?
type error: `aim()` expects `at` to be an `Enemy`, got a string
  --> main.gs:10:5
   |
10 |     aim("dragon");
   |     ^^^
   |
   = `at` is declared at main.gs:5:18
2 problems in 1 file
```

## Reading types

`ghost:reflect` tells a program what a class or a function declares.

`reflect.parameters()` takes a function, or a class for what `new` needs. It answers a map for
each parameter, with its `name`, its `types`, and whether it is `nullable`, `optional` or the
`rest`. A `default` is there too, if it is written out. The types are strings such as
`"number"`, but a class is the class itself, so you can make one:

```ghost
import "ghost:reflect";

class Clock { now(): number { return 12; } }

class Greeter {
    constructor(private clock: Clock, private name: string = "Ada") {}

    greet(): string { return `${this.clock.now()}: hello ${this.name}`; }
}

// Makes a class, and first whatever its constructor asks for.
function make(wanted) {
    const needed = reflect.parameters(wanted).filter(parameter => !parameter.optional);

    return new wanted(...needed.map(parameter => make(parameter.types[0])));
}

console.log(make(Greeter).greet()); // 12: hello Ada
```

Classes, traits and interfaces can be the keys of a map. With that, a few more lines remember
what was made, or which class to use for an interface.

`reflect.result()` answers the `types` a function gives back, and whether that is `nullable`.
`reflect.members()` lists the fields, methods, getters, setters and cases of a class, with
those of its parents and traits:

```ghost
import "ghost:reflect";

class Enemy {
    health: number = 100;
    private secret = "weak spot";

    hit(damage: number) { this.health -= damage; }
}

for (let member in reflect.members(Enemy)) {
    console.log(member.kind, member.name, member.types, member.private);
}
// field health ["number"] false
// field secret [] true
// method hit [] false
```

It only tells what is there. Private members stay private.
