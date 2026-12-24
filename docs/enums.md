# Enums

An enum is a type with a few values that all have a name. Use one where you would
otherwise pass around strings like `"idle"`.

```ghost
enum State { Idle, Running, Done }

let state = State.Idle;

console.log(state);                  // State.Idle
console.log(state == State.Idle);    // true
console.log(state is State);         // true
```

A string that is spelled wrong is only another string. A case that is spelled wrong is
an error, which knows what you meant:

```ghost
enum State { Idle, Running, Done }

let state = State.Runing; // property error: enum `State` has no case `Runing`
```

Enums and `switch` belong together:

```ghost
enum State { Idle, Running, Done }

let describe = state => switch (state) {
    case State.Idle { "waiting" }
    case State.Running { "busy" }
    case State.Done { "finished" }
};

console.log(describe(State.Running)); // busy
```

## Names and values

Each case has a `name` and a `value`. The value is the name, unless you write another
string or a number. That is useful for what is stored in a file or sent somewhere.

```ghost
enum Suit { Hearts = "H", Spades = "S" }

console.log(Suit.Hearts.name, Suit.Hearts.value); // Hearts H
```

`from()` finds the case with a value, and answers `null` if there is none. `cases()` is
a list of all of them.

```ghost
enum Suit { Hearts = "H", Spades = "S" }

console.log(Suit.from("S"));                // Suit.Spades
console.log(Suit.from("?") ?? Suit.Hearts); // Suit.Hearts
console.log(Suit.cases());                  // [Suit.Hearts, Suit.Spades]
```

`json.encode()` writes the value of a case.

## Methods

After the cases, and a `;`, an enum can have methods, getters and static methods. In a
method, `this` is the case.

```ghost
enum Direction {
    Up, Down, Left, Right;

    get isVertical() { return this == Direction.Up or this == Direction.Down; }

    opposite() {
        return switch (this) {
            case Direction.Up { Direction.Down }
            case Direction.Down { Direction.Up }
            case Direction.Left { Direction.Right }
            case Direction.Right { Direction.Left }
        };
    }
}

console.log(Direction.Up.opposite(), Direction.Left.isVertical); // Direction.Down false
```

An enum can implement interfaces, as a class does. It can't have fields or a
constructor, and nothing can extend it: a case never changes, and the ones you write are
all there will ever be.

## As the key of a map

A case can be the key of a map, which keeps things about each case together:

```ghost
enum Tile { Grass, Water }

let speed = { Tile.Grass: 1.0, Tile.Water: 0.4 };

console.log(speed[Tile.Water]); // 0.4
```
