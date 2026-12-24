# Spinner

Turns as long as something goes on. It comes from `ghost:terminal`.

```ghost
import { App, Spinner } from "ghost:terminal";

class Loading extends App {
    spinner = new Spinner({ title: "Loading the map", kind: "moon" });

    view() { return this.spinner.view(); }
}
```

It is an `App`, so it has everything that one has.

### `new Spinner(options: map = {})`

A spinner. Options are `title`, `kind`, `color`, and `frames` and `time` in milliseconds for one of your own.
Kinds are `"dots"`, `"dot"`, `"jump"`, `"line"`, `"points"`, `"pulse"`, `"bounce"`, `"moon"`, `"globe"` and
`"monkey"`.

### `title: string`

What is beside it.

### `view(): string`

What it looks like now. The app is drawn again by itself.
