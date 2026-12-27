# Set

Things that are each in it once, however often they are added.

```ghost
const found = new Set(["key", "map"]);
found.add("lamp");
found.add("key");
console.log(found.length(), found.contains("lamp")); // 3 true

for (let item in found) {
    console.log(item);
}
// key
// map
// lamp
```

It needs no import. Asking whether something is in it takes as long for a million things as for ten, which
is what a list can't do. It holds what can be the key of a map: strings, numbers, booleans, dates, classes
and instances. Things stay in the order they were added in, and two sets are the same if the same things
are in them.

### `new Set(items: list | Set = [])`

A set of what is in a list, or a copy of another.

## Changing it

### `add(item): boolean`

Puts something in, and answers whether it is new.

```ghost
const visited = new Set();
for (let room in ["hall", "attic", "hall"]) {
    if (visited.add(room)) { console.log(`Welcome to the ${room}`); }
}
// Welcome to the hall
// Welcome to the attic
```

### `remove(item): boolean`

Takes something out, and answers whether it was there.

## Asking

### `contains(item): boolean`

Whether something is in it.

### `length(): number`

How many things are in it.

### `isEmpty(): boolean`

Whether nothing is in it.

### `isSubsetOf(other: Set): boolean`

Whether all of it is in the other one, too.

## Making a new one

### `union(other: Set): Set`

What is in one or the other.

```ghost
const mine = new Set(["sword", "rope"]);
const yours = new Set(["rope", "lamp"]);
console.log(mine.union(yours));        // Set ["sword", "rope", "lamp"]
console.log(mine.intersection(yours)); // Set ["rope"]
console.log(mine.difference(yours));   // Set ["sword"]
```

### `intersection(other: Set): Set`

What is in both.

### `difference(other: Set): Set`

What is in this one and not in the other.

### `toList(): list`

A list of what is in it.

### `toString(): string`

The set as text.
