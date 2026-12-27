# Process

A program that runs beside this one. It comes from `start()` of `ghost:process`.

```ghost
import { start } from "ghost:process";

const names = start("sort");
names.write("Bob\nAda\n");

const sorted = await names.finish();
console.log(sorted.isOk(), names.isRunning); // true false
```

### `id: number`

The number that the system knows it by.

### `isRunning: boolean`

Whether it has not ended yet.

### `write(content: string | Bytes)`

Sends it something to read. If it has ended, nobody gets it.

### `readLine(): Promise`

The next line that it prints, without its end, and `null` after the last.

### `eachLine(work: function): Promise`

Calls a function with every line there is to come. The promise is settled after the last.

### `finish(): Promise`

Says that there is nothing more to read, and waits until the program has ended. The answer is its `Result`,
with what nobody has read.

### `stop()`

Asks it to end, and makes it if it still runs five seconds later.
