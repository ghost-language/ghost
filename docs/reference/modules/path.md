# ghost:path

Puts paths together and takes them apart. None of it looks at what is on the disk.

```ghost
import "ghost:path";

console.log(path.basename("maps/village.map")); // village.map
console.log(path.extname("maps/village.map"));  // .map
console.log(path.dirname("maps/village.map"));  // maps
```

### `join(...parts: string): string`

The parts as one path, with what the system puts between them.

### `basename(path: string): string`

The last part of a path.

### `dirname(path: string): string`

A path without its last part.

### `extname(path: string): string`

The end of a file's name from its dot on, or an empty string.

### `isAbsolute(path: string): boolean`

Whether a path begins at the root of the disk.
