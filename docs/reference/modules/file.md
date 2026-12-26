# ghost:file

Reads and writes files.

```ghost
import "ghost:file";

if (file.exists("notes.txt")) {
    console.log(file.read("notes.txt"));
}
```

A path begins at the folder of the program, wherever it was started from. A game keeps what it saves with
`lumen:filesystem` instead, because it may not write in its own folder.

## Reading

### `read(path: string): string`

All that is in a file.

### `readBytes(path: string): Bytes`

All that is in a file that is not text, such as a picture.

### `exists(path: string): boolean`

Whether there is a file or a folder.

### `isDirectory(path: string): boolean`

Whether it is a folder. It is an error if nothing is there.

### `size(path: string): number`

How many bytes a file has.

### `list(path: string): list`

The names of what is in a folder, without what is in the folders in it.

## Writing

### `write(path: string, content: string | Bytes)`

Writes something in place of all that is in a file, and makes the file if there is none.

### `append(path: string, content: string | Bytes)`

Adds a line at the end of a file, and makes the file if there is none. Bytes are added as they are, with
no end of a line after them.

### `mkdir(path: string)`

Makes a folder, and those that it is in.

### `copy(source: string, destination: string)`

Copies a file. One that has that name already is written over.

### `move(source: string, destination: string)`

Gives a file or a folder another name, or puts it elsewhere.

### `delete(path: string)`

Deletes a file, or a folder with nothing in it.
