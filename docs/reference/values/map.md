# map

Values that each have a key.

```ghost
const player = { name: "Ada", health: 90 };
player.health -= 20;
player["gold"] = 5;

for (let key, value in player) {
    console.log(key, value);
}
// name Ada
// health 70
// gold 5
```

A key that isn't there answers `null`. Entries stay in the order they were added in.
A key in brackets is worked out: `{ [kind]: 1 }` has the value of `kind` as its key. Strings, numbers,
booleans, dates, classes and instances can be keys.

## Reading

### `get(key, default = null)`

The value of a key, or `default` if the key isn't there.

### `has(key): boolean`

Whether a key is there, whatever its value.

### `keys(): list`

All keys.

### `values(): list`

All values.

### `entries(): list`

A list of a key and its value for each entry.

```ghost
console.log({ a: 1, b: 2 }.entries()); // [["a", 1], ["b", 2]]
```

### `length(): number`

How many entries it has.

### `isEmpty(): boolean`

Whether it has none.

## Changing

### `set(key, value): map`

Gives a key a value, and answers the map.

### `remove(key)`

Takes a key away and answers its value, or `null` if it wasn't there.

### `merge(other: map): map`

A new map with the entries of both. Where both have a key, the value is that of the other.

```ghost
const options = { volume: 1, isFullscreen: false }.merge({ volume: 0.5 });
console.log(options.volume); // 0.5
```

## Turning into something else

### `toString(): string`

The map as text.
