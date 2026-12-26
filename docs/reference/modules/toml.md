# ghost:toml

Reads and writes TOML, for files with settings that people write themselves.

```ghost
import "ghost:toml";

const settings = toml.decode(`
title = "Tower"

[window]
size = [800, 600] # in pixels
`);
console.log(settings.title, settings.window.size[0]); // Tower 800
```

### `decode(text: string): map`

What the text says. It is an error if it is no TOML, and the message has the line.

A day, with or without a time, is a date. One that names no zone is in UTC. A time without a day stays a
string.

### `encode(value: map): string`

A map as TOML, with a part of its own for each map in it. TOML has no `null`, so that is an error.

```ghost
import "ghost:toml";

console.log(toml.encode({ volume: 0.5, keys: { jump: "space" } }));
// volume = 0.5
//
// [keys]
// jump = "space"
//
```
