# Bytes

Numbers from 0 to 255 in a row: what files, networks and pictures are made of.

```ghost
const bytes = "Hi!".toBytes();
console.log(bytes, bytes.length()); // Bytes [48 69 21] 3

bytes[0] = 65;
console.log(bytes[0], bytes.toText()); // 65 Ai!
```

It needs no import. A string is always text, so what isn't goes in one of these. `file.readBytes()` reads
them, and `file.write()` writes them. They are shown as people who look into files write them, with two
signs for each: `ff` is 255.

One that isn't there answers `null`. Writing past the end makes room, with zeros in between.

### `new Bytes(content: number | list | Bytes = 0)`

So many zeros, the numbers in a list, or a copy of others.

```ghost
console.log(new Bytes(3), new Bytes([1, 2, 255])); // Bytes [00 00 00] Bytes [01 02 ff]
```

## Adding to them

### `push(byte: number): number`

Puts one at the end, and answers how many there are now.

### `append(more: Bytes | list | string): Bytes`

Puts others at the end, and answers these.

## Numbers of several bytes

Files write larger numbers with several bytes. What a number is written as has a name: `int8`, `int16`,
`int32` and `int64` for whole numbers, `uint8`, `uint16` and `uint32` for those that are never below zero,
and `float32` and `float64` for the others. The smallest part comes first, as in most files. `be` after
the name puts the largest first, as pictures and networks do: `uint32be`.

### `read(index: number, form: string): number`

The number that begins at a place. All of it has to be there.

```ghost
const size = new Bytes([0, 0, 2, 128]);
console.log(size.read(0, "uint32be")); // 640
```

### `write(index: number, form: string, number: number): Bytes`

Writes a number at a place, and answers these bytes.

```ghost
const header = "IHDR".toBytes();
header.write(header.length(), "uint32be", 640);
console.log(header); // Bytes [49 48 44 52 00 00 02 80]
```

## Asking

### `length(): number`

How many there are.

### `isEmpty(): boolean`

Whether there are none.

### `contains(part: number | string | Bytes | list): boolean`

Whether a byte is among them, or several in a row.

### `indexOf(part: number | string | Bytes | list): number`

Where a byte is for the first time, or several in a row, and -1 if they aren't there.

## Turning into something else

### `slice(start: number, end: number = length()): Bytes`

A copy of those from `start` up to `end`, without the one at `end`. Both have to be among them.

### `concat(other: Bytes | list | string): Bytes`

These and others after them, as new ones.

### `toText(): string`

The text that they are in UTF-8. It is an error if they are none.

### `toList(): list`

A list of numbers.

### `toMatrix(rows: number, columns: number, form: string = "float64"): Matrix`

The numbers that `matrix.toBytes()` wrote. There have to be as many bytes as the matrix takes.

```ghost
import { Matrix } from "ghost:math";

const bytes = new Matrix([[1, 2]], "float32").toBytes();
console.log(bytes.toMatrix(1, 2, "float32")); // Matrix 1×2 [[1, 2]]
```

### `toString(): string`

The bytes as they are shown, which stops after 32.
