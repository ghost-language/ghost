# Error

What a program throws when something goes wrong, and what `catch` gets.

```ghost
try {
    throw new Error("the door is locked");
} catch (error) {
    console.log(error.message); // the door is locked
}
```

The mistakes that Ghost finds are errors too. A class of your own that extends `Error` can say more.
It needs no import.

### `new Error(message: string, cause: Error? = null)`

An error with a message. `cause` is the one that led to it, and is shown with it.

### `message: string`

What went wrong.

### `cause: Error?`

The error that led to this one, or `null`.

### `kind: string`

What sort of mistake it is, such as `type error` or `value error`.

```ghost
try {
    "one".toNumber();
} catch (error) {
    console.log(error.kind); // value error
}
```

### `report(): string`

The whole report, as Ghost shows it when nothing catches the error.

### `toString(): string`

The kind and the message.
