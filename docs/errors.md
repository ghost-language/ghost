# Errors

When something fails, a program stops and says what went wrong. With `try` and `catch`
it can do something else instead.

```ghost
import "ghost:json";

function readSettings(text) {
    try {
        return json.decode(text);
    } catch (error) {
        console.log(error.message);

        return { volume: 5 };
    }
}

console.log(readSettings("{\"volume\": 8}")); // {volume: 8}
console.log(readSettings("not JSON").volume); // 5
```

The `try` block runs until something in it fails. The rest of it is then skipped and the
`catch` block runs. If nothing fails, the `catch` block is skipped, and the `try` has cost next to
no time.

It does not matter how deep the failure was. A function called in the block may have
failed, or one that it called.

## What is caught

`catch` gets an error, which knows this:

| | |
|---|---|
| `error.message` | What went wrong, in a sentence |
| `error.kind` | What the report begins with, such as `"type error"` or `"system error"` |
| `error.cause` | The error that led to this one, or `null` |
| `error.report()` | All that Ghost would have shown, with the place and the calls |

```ghost
let score = null;

try {
    score.points += 10;
} catch (error) {
    console.log(error.kind);    // property error
    console.log(error.message); // `score` is null, so it has no `points`
}
```

When the error does not matter, leave it out:

```ghost
import "ghost:json";

let save = try { json.decode("oops") } catch { null };

console.log(save); // null
```

As this shows, `try` has a value, like `if` and `switch`: that of the last statement in
the block that ran to its end.

## Throwing one

`throw` fails on purpose:

```ghost
function take(items, count) {
    if (count > items.length()) {
        throw new Error(`there are only ${items.length()} left`);
    }

    return items.slice(0, count);
}

take(["torch"], 3); // error: there are only 1 left
```

Only an error can be thrown, so whatever catches it can always ask for its `message`.
`throw` can stand wherever a value can:

```ghost
let volume = 11;
let level = volume <= 10 ? volume : throw new Error("that is too loud");
```

To say what has to be true at some place there is `assert`, which fails if it isn't:
see [Testing](testing.md).

## Errors of your own

A class that extends `Error` can say more:

```ghost
class OutOfStock extends Error {
    constructor(readonly item, readonly left) {
        super(`there are only ${left} of ${item}`);
    }
}

function buy(item, count) {
    throw new OutOfStock(item, 2);
}

try {
    buy("rope", 5);
} catch (error) {
    if (error is OutOfStock) {
        console.log("Buying", error.left, "instead"); // Buying 2 instead
    } else {
        throw error;
    }
}
```

`catch` gets every error. To deal with only some of them, ask with `is` and `throw` the
others again. An error that is thrown again still says where it happened first.

## Saying more about an error

What fails deep down often says little about what the program was doing. Give the first
error to the new one, and the report shows both:

```ghost
import "ghost:json";

function load(slot, text) {
    try {
        return json.decode(text);
    } catch (error) {
        throw new Error(`save ${slot} is damaged`, error);
    }
}

try {
    load(3, "?");
} catch (error) {
    console.log(error.message);    // save 3 is damaged
    console.log(error.cause.kind); // value error
}
```

## Good to know

- There is no `finally`. What always has to happen goes after the `catch` block.
- Variables keep what they were given before the failure. An assignment whose value could
  not be worked out changes nothing.
- `os.exit()` and `ghost.abort()` end the program, and nothing catches that.
- Something wrong with how a file is written is found before any of it runs, so no `try`
  in the same file can catch it.
