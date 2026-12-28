# Matrix

Rows and columns of numbers, side by side in memory. It comes from `ghost:math`.

```ghost
import { Matrix } from "ghost:math";
import "ghost:math";

const prices = new Matrix([[1, 2], [4, 3], [2, 1]]);
const wants = new Matrix([[2, 1, 0], [0, 3, 1]]);

console.log(math.matmul(wants, prices)); // Matrix 2×2 [[6, 7], [14, 10]]
console.log(prices * 2 + 1);             // Matrix 3×2 [[3, 5], [9, 7], [5, 3]]
```

Working with many numbers this way is several times faster than with lists. `+ - * / %` go number by
number, by the rules that lists have. The functions of `math` take one wherever they take a list, and
answer one. [Matrices](../../matrices.md) has more about it.

`matrix[0]` is an error: the row would be a copy, and what is written into it lost.

### `new Matrix(content: list | Matrix | number, columns?: number, form: string = "float64")`

One with the rows of a list, a copy of another, or so many rows and columns of zeros. The form is the last
argument: `float64`, as numbers are elsewhere, or `float32`, which takes half the memory and has about seven
digits.

```ghost
import { Matrix } from "ghost:math";

console.log(new Matrix(2, 3));                  // Matrix 2×3 [[0, 0, 0], [0, 0, 0]]
console.log(new Matrix([[1], [2]], "float32")); // Matrix 2×1 [[1], [2]]
```

A list of numbers is one row.

### `rows: number`

How many rows there are.

### `columns: number`

How many columns there are.

### `form: string`

`"float32"` or `"float64"`.

## One number

### `read(row: number, column: number): number`

The number at a place, counted from 0, and `null` outside.

### `write(row: number, column: number, number: number): Matrix`

Changes one in place, and answers this matrix. Outside is an error, as a matrix doesn't grow.

```ghost
import { Matrix } from "ghost:math";

const board = new Matrix(2, 2);
board.write(1, 0, 5);
console.log(board, board.read(1, 0), board.read(7, 7)); // Matrix 2×2 [[0, 0], [5, 0]] 5 null
```

## Rows and columns

### `sumRows(): Matrix`

The sum of each row, in one column. So `matrix / matrix.sumRows()` makes each row come to 1.

```ghost
import { Matrix } from "ghost:math";

const votes = new Matrix([[1, 3], [2, 2]]);
console.log(votes / votes.sumRows()); // Matrix 2×2 [[0.25, 0.75], [0.5, 0.5]]
```

### `maxRows(): Matrix`

The largest number of each row, in one column.

### `sumColumns(): Matrix`

The sum of each column, in one row.

### `pickRows(rows: list): Matrix`

A new one with these rows, in this order and as often as they are named.

```ghost
import { Matrix } from "ghost:math";

const letters = new Matrix([[1, 1], [2, 2], [3, 3]]);
console.log(letters.pickRows([2, 0, 2])); // Matrix 3×2 [[3, 3], [1, 1], [3, 3]]
```

### `addToRows(rows: list, other: Matrix | list): Matrix`

Adds the rows of another to these rows, in place, and answers this matrix. A row that is named twice gets both.

```ghost
import { Matrix } from "ghost:math";

const totals = new Matrix(3, 2);
totals.addToRows([0, 2, 0], [[1, 1], [5, 5], [2, 2]]);
console.log(totals); // Matrix 3×2 [[3, 3], [0, 0], [5, 5]]
```

### `sliceColumns(start: number, end: number = columns): Matrix`

The columns from one place up to another, which is not among them.

### `concatColumns(other: Matrix | list): Matrix`

A new one, with the columns of another behind these.

```ghost
import { Matrix } from "ghost:math";

const both = new Matrix([[1, 2], [3, 4]]).concatColumns([[9], [8]]);
console.log(both, both.sliceColumns(1)); // Matrix 2×3 [[1, 2, 9], [3, 4, 8]] Matrix 2×2 [[2, 9], [4, 8]]
```

## As something else

### `toList(): list`

A list of the rows, each of which is a list.

### `toBytes(): Bytes`

The numbers row by row, for a file. `bytes.toMatrix()` reads them again.

### `toString(): string`

Its size, and the numbers. Of a large one only the first few are shown.
