# ghost:test

Tests for `ghost test`.

```ghost
import { test, fails } from "ghost:test";

function heal(health, amount) {
    assert amount > 0;

    return (health + amount).clamp(0, 100);
}

test("health never goes above 100", () => {
    assert heal(90, 30) == 100;
});

test("an amount below zero is a mistake", () => {
    assert fails(() => heal(10, -5)).kind == "assertion error";
});
```

### `test(name: string, check: function)`

Calls a function, and says whether it failed. An `async` one is waited for.

### `fails(act: function): Error`

Calls a function that has to fail, and answers its error.
