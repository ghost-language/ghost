# list

Values in an order.

```ghost
const bag = ["sword", "rope"];
bag.push("torch");

for (let item in bag) {
    console.log(item);
}
// sword
// rope
// torch

console.log(bag[0], bag.length()); // sword 3
```

Positions count from 0. One that isn't there answers `null`. `+ - * / %` work on every number in a list:
`[1, 2] * 3` is `[3, 6]`. To join two lists, use `concat()`.

## Changing it

These change the list itself.

### `push(value): number`

Puts a value at the end, and answers how long the list is now.

### `pop()`

Takes the last value away and answers it, or `null` if there is none.

### `unshift(value): number`

Puts a value at the front, and answers how long the list is now.

### `shift()`

Takes the first value away and answers it, or `null` if there is none.

### `insertAt(index: number, value): number`

Puts a value at a position, and answers how long the list is now. What was there moves on. A position
outside of the list means its nearer end.

### `removeAt(index: number)`

Takes the value at a position away and answers it, or `null` if there is none.

```ghost
const queue = ["Ada", "Ben", "Cleo"];
console.log(queue.removeAt(1), queue); // Ben ["Ada", "Cleo"]
```

## Asking

### `length(): number`

How many values it has.

### `isEmpty(): boolean`

Whether it has none.

### `first()`

The first value, or `null` if there is none.

### `last()`

The last value, or `null` if there is none.

### `contains(value): boolean`

Whether a value is in it. Lists and maps are the same if what is in them is.

### `indexOf(value): number`

Where a value is for the first time, or -1 if it isn't there.

### `find(test: function)`

The first value for which a function answers true, or `null`. The function gets the value and its
position.

```ghost
const enemies = [{ name: "bat", health: 0 }, { name: "ogre", health: 40 }];
console.log(enemies.find((it) => it.health > 0).name); // ogre
```

### `findIndex(test: function): number`

The position of the first value for which a function answers true, or -1.

### `some(test: function): boolean`

Whether a function answers true for one value at least.

### `every(test: function): boolean`

Whether a function answers true for all of them.

## Making a new one

These leave the list as it is.

### `map(change: function): list`

What a function makes of each value. The function gets the value and its position.

```ghost
console.log([1, 2, 3].map((it) => it * it)); // [1, 4, 9]
```

### `filter(test: function): list`

The values for which a function answers true.

```ghost
console.log([5, 12, 8].filter((it) => it > 6)); // [12, 8]
```

### `reduce(step: function, start = first())`

One value, made step by step: the function gets what there is so far, the next value and its position.

```ghost
console.log([4, 8, 2].reduce((sum, it) => sum + it, 0)); // 14
```

### `sort(compare?: function): list`

In order. Numbers and strings know theirs. For anything else a function gets two values, and answers a
number below zero if the first comes first.

```ghost
const scores = [{ who: "Ada", points: 3 }, { who: "Ben", points: 9 }];
const best = scores.sort((a, b) => b.points - a.points);
console.log(best[0].who); // Ben
```

### `reverse(): list`

In the other order.

### `slice(start: number, end: number = length()): list`

The values from `start` up to `end`, without the one at `end`. Both have to be in the list.

### `tail(): list`

All values but the first, or `null` if there are none.

### `concat(other: list): list`

Its values and those of another after them.

### `unique(): list`

Each value once.

### `flatten(): list`

The values of the lists in it, however deep they are.

### `flatMap(change: function): list`

What a function makes of each value. If that is a list, its values are taken one by one.

### `chunk(size: number): list`

Lists of so many values each. The last one has what is left.

```ghost
console.log([1, 2, 3, 4, 5].chunk(2)); // [[1, 2], [3, 4], [5]]
```

### `fill(value, start: number = 0, end: number = length()): list`

With one value in every place from `start` up to `end`.

## Everything else

### `each(act: function): list`

Calls a function with each value and its position, and answers the list.

### `join(separator: string): string`

All values as one text.

```ghost
console.log(["sword", "rope"].join(", ")); // sword, rope
```

### `toString(): string`

The list as text.
