# Matrices

A list can hold anything, so Ghost has to look at each thing in it before it can work with it. A `Matrix`
holds only numbers, in rows and columns. That makes it several times faster where there are many: a
neural network, a map of heights, ten thousand particles.

```ghost
import { Matrix } from "ghost:math";
import "ghost:math";

const heights = new Matrix([[1, 2, 3], [4, 5, 6]]);

console.log(heights * 10);        // Matrix 2×3 [[10, 20, 30], [40, 50, 60]]
console.log(math.sqrt(heights * heights) == heights); // true
console.log(math.sum(heights));   // 21
```

For a few numbers a list is the better choice. It can grow, and `list[2] = 5` is short.

## Making one

```ghost
import { Matrix } from "ghost:math";

console.log(new Matrix(2, 3));         // Matrix 2×3 [[0, 0, 0], [0, 0, 0]]
console.log(new Matrix(1, 4) + 0.5);   // Matrix 1×4 [[0.5, 0.5, 0.5, 0.5]]
console.log(new Matrix([[1, 2], [3, 4]])); // Matrix 2×2 [[1, 2], [3, 4]]
```

There are always two dimensions. A list of numbers becomes one row.

## Arithmetic

`+ - * / %` go number by number. Two matrices have to be of the same size, or one of them has a
single row or column, which is then used for all of them:

```ghost
import { Matrix } from "ghost:math";

const table = new Matrix([[1, 2], [3, 4]]);

console.log(table + [10, 20]);        // Matrix 2×2 [[11, 22], [13, 24]]
console.log(table - table.maxRows()); // Matrix 2×2 [[-1, 0], [-1, 0]]
```

Everything in `math` that takes a list takes a matrix, and answers with one if it answered with a list.
What is true of a number, such as `math.isPositive()`, gives 1 for true and 0 for false. So it can be
multiplied with:

```ghost
import { Matrix } from "ghost:math";
import "ghost:math";

const slopes = new Matrix([[-2, 3], [5, -1]]);
const steps = new Matrix([[1, 2], [3, 4]]);
console.log(steps * math.isPositive(slopes)); // Matrix 2×2 [[0, 2], [3, 0]]
```

The product of two matrices is `math.matmul(a, b)`, and `math.transpose(a)` makes rows of the columns.

## float32 and float64

A number in Ghost takes eight bytes and has about sixteen digits. That is `float64`, and a matrix is of
it unless you say otherwise. `float32` has four bytes and about seven digits. It is about twice as fast,
and a neural network learns as well with it:

```ghost
import { Matrix } from "ghost:math";

const weights = new Matrix(64, 256, "float32");
console.log(weights.form, (weights * 2 + 1).form); // float32 float32
```

What is worked out from a matrix has its form, so say it only where the first ones are made. Two forms
together are an error, as one of them would have to change without a word. `new Matrix(matrix, "float64")`
makes one of the other form.

A float32 is not quite the number that was put in:

```ghost
import { Matrix } from "ghost:math";

console.log(new Matrix([0.1], "float32").read(0, 0)); // 0.10000000149011612
```

## In a neural network

`softmax` makes shares of numbers: each row comes to 1. With a matrix it reads as it is explained.

```ghost
import { Matrix } from "ghost:math";
import "ghost:math";

function softmax(scores) {
    const sizes = math.exp(scores - scores.maxRows());

    return sizes / sizes.sumRows();
}

console.log(softmax(new Matrix([[1, 1], [2, 2]]))); // Matrix 2×2 [[0.5, 0.5], [0.5, 0.5]]
```

`pickRows()` looks up a row for each letter or word, and `addToRows()` is the way back, when each of
them gets its slopes.

## Saving one

```ghost
import { Matrix } from "ghost:math";

const weights = new Matrix([[1, 2], [3, 4]], "float32");
const bytes = weights.toBytes();

console.log(bytes.length(), bytes.toMatrix(2, 2, "float32") == weights); // 16 true
```

`file.write()` and `file.readBytes()` do the rest. The size and the form are not in the bytes, so a
program has to know them.

[The reference](reference/modules/matrix.md) has every method.
