# ghost:reflect

What classes and functions declare: for a menu that is made from the fields of a class, or a saved game
that is read back into them.

```ghost
import "ghost:reflect";

class Enemy {
    health: number = 100;
    name: string? = null;
}

for (let member in reflect.members(Enemy)) {
    console.log(member.name, member.types, member.nullable);
}
// health ["number"] false
// name ["string"] true
```

A type is told by `types`, a list with a name for each kind of value and the class itself for a class, and
by `nullable`, which says whether it takes `null`. What says more than a name is a map with a `kind`:

| In the type | In `types` |
|---|---|
| `"easy"` | `{ kind: "exact", value: "easy" }` |
| `list<number>`, `Set<number>` | `{ kind: "list", items: … }`, `{ kind: "Set", items: … }` |
| `map<string, number>` | `{ kind: "map", keys: …, values: … }` |
| `{ x: number }` | `{ kind: "map", fields: { x: … } }` |

Where a `…` stands is a map again, with `types` and `nullable`.

### `members(class): list`

A map for each member of a class, a trait, an interface or an enum: `name`, `kind`, `static`, `private`,
`readonly`, `abstract`, `types` and `nullable`. A method also has `parameters` and `async`.

### `parameters(function): list`

A map for each parameter: `name`, `types`, `nullable`, `optional`, `rest`, and `default` if that is written
out. For a class they are those of its constructor.

### `result(function): map`

The type of what a function gives back.

### `type(type): map`

What a `type` of the program stands for, with `types` and `nullable`.

```ghost
import "ghost:reflect";

type Level = "easy" | "hard";

const words = reflect.type(Level).types.map(one => one.value);
console.log(words); // ["easy", "hard"]
```
