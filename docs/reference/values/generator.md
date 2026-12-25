# Generator

What a function with `yield` answers: values that are made one by one, when somebody wants them.

```ghost
function countdown(start) {
    for (let number = start; number > 0; number--) {
        yield number;
    }
}

for (let number in countdown(3)) {
    console.log(number);
}
// 3
// 2
// 1
```

### `next()`

Goes on to the next `yield` and answers its value, or `null` if there are no more.

### `isDone: boolean`

Whether there are no more values.

### `toString(): string`

The generator as text.
