# Testing

`ghost test` runs the tests of a program. They go in files that end in `.test.gs`, next to
what they test:

```ghost
// player.gs
export class Player {
    readonly name;
    health = 100;

    constructor(name) { this.name = name; }

    hit(damage) { this.health -= damage; }
}
```

```ghost
// player.test.gs
import { test } from "ghost:test";
import { Player } from "player";

test("a hit takes health away", () => {
    const player = new Player("Ada");
    player.hit(30);
    assert player.health == 70;
});

test("nobody has less than no health", () => {
    const player = new Player("Ada");
    player.hit(130);
    assert player.health == 0;
});
```

```
player.test.gs
  ✓ a hit takes health away
  ✗ nobody has less than no health

✗ nobody has less than no health

assertion error: `player.health` is -30, not 0
  --> player.test.gs:14:26
   |
14 |     assert player.health == 0;
   |                          ^^

1 failed, 1 passed
```

## Saying what has to be true

`assert` is a word of the language. After it goes any condition, and there is nothing else to
learn: no `toBe`, no `toContain`. If it holds, the program goes on. If not, it fails, and the
report says what the values were:

```ghost
const player = { health: 80, items: ["torch"] };

assert player.health > 50;
assert player.health == 80 and player.items.length() == 1;
assert !player.items.contains("sword");
```

- With `and` between several conditions, the report is about the one that did not hold.
- Of two lists or maps it says where they differ, however deep that is:
  `player.items[1]` is missing, and should be `"rope"`.
- Of two long texts it shows the part, or the line, that is not the same.

It does not have to be in a test. Anywhere in a program it says what the lines after it count
on. It always runs, and costs what the condition costs.

## Errors that should happen

`fails` calls a function that has to fail, and answers the error:

```ghost
import { test, fails } from "ghost:test";

function take(items, count) {
    if (count > items.length()) { throw new Error("there are not that many"); }

    return items.slice(0, count);
}

test("nobody takes more than there is", () => {
    const error = fails(() => take(["torch"], 3));
    assert error.message == "there are not that many";
});
```

If nothing fails, the test does.

## Which tests run

```
ghost test                      every .test.gs file in this folder and those in it
ghost test src/player.test.gs   one file, and the name of each test
ghost test --only "a hit"       tests with these words in their name
```

- Every file is a program of its own, so nothing that one does to its variables is seen by
  another. In a file, tests run from top to bottom, and share what is outside of them.
- A test that fails does not stop the others. What fails outside of any test ends that file.
- What a test prints is shown under its name.
- An import is looked for next to the file, then in the folders around it, up to the one
  that `ghost test` was started in. So tests can also have a folder of their own.

`test` is a function like any other, which makes a table of tests a loop:

```ghost
import { test } from "ghost:test";

for (let [text, count] in [["", 0], ["ghost", 5], ["héllo", 5]]) {
    test(`"${text}" has ${count} letters`, () => {
        assert text.length() == count;
    });
}
```

## Editors, agents and build servers

It ends with 1 if a test failed or if there was none. `--json` answers in a form for other
programs, with one object on one line. This is one, laid out to be read:

```json
{
  "files": [{
    "file": "player.test.gs",
    "tests": [
      { "name": "a hit takes health away", "passed": true, "milliseconds": 0.012 },
      {
        "name": "nobody has less than no health",
        "passed": false,
        "milliseconds": 0.013,
        "problem": {
          "kind": "assertion error",
          "message": "`player.health` is -30, not 0",
          "file": "player.test.gs", "line": 14, "column": 26, "length": 2
        }
      }
    ],
    "skipped": 0,
    "problems": []
  }]
}
```

A `problem` is what [`ghost check --json`](checking.md) answers, with `differences` if there
are several. `printed` is there if a test printed something, `skipped` counts those that
`--only` left out, and `problems` holds what failed outside of any test.
