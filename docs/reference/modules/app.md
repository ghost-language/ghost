# App

A program that fills a part of the terminal or all of it, and answers to keys. It comes from `ghost:terminal`.

```ghost
import { App, simulate } from "ghost:terminal";

class Counter extends App {
    count = 0;

    key(key) {
        if (key == "up") { this.count += 1; }
        if (key == "q") { this.quit(this.count); }
    }

    view() {
        return `${this.count} so far`;
    }
}

const screen = simulate(new Counter());
await screen.press("up", "up");
console.log(screen.text); // 2 so far
```

`await run(new Counter())` runs it in a terminal. It is drawn again whenever something has happened. The
methods up to `interrupt()` are for a class to write, and only `view()` has to be there.

### `view(): string`

What the app looks like now.

### `toString(): string`

What `view()` gives, so an app can be put into the tag of another: `<Column>{this.list}</Column>`.

### `start()`

Called once, when the app begins.

### `key(key: string)`

Called for each key, with a name such as `"a"`, `"enter"`, `"up"` or `"ctrl+s"`.

### `paste(text: string)`

Called when a text is pasted.

### `mouse(event: map)`

Called when the mouse did something, if `run()` was told `mouse: true`. The map has `action`, `button`,
`column` and `row`.

### `resize(width: number, height: number)`

Called when the terminal has another size.

### `release(key: string)`

Called when a key is let go, if `run()` was told so and the terminal can tell.

### `focused(isFocused: boolean)`

Called when the window gets the keyboard or loses it.

### `interrupt()`

Called for Ctrl-C. An app that doesn't write it ends the program.

### `quit(answer = null)`

Ends the app. The answer is what `run()` gives back.

### `every(milliseconds: number, work: function): Promise`

Calls a function again and again, until the app ends.

### `window(options: map)`

Changes what `run()` was told while the app runs, such as `title` or `fullScreen`.

### `suspend()`

Gives the terminal back to the shell until somebody asks for the program again.

### `isRunning: boolean`

Whether it runs.
