# ghost:math

Everything beyond `+ - * /`: rounding, angles, chance curves, statistics and matrices.

```ghost
import "ghost:math";

const reach = math.distance(0, 0, 3, 4);
console.log(reach, math.clamp(reach, 0, 2)); // 5 2
```

Most functions take a list where they take a number, and answer a list: `math.sqrt([4, 9])` is `[2, 3]`.
Angles are in radians: half a turn is `math.pi`. For numbers by chance there is `ghost:random`.

## In games

### `clamp(value, low, high)`

The value, or the nearer end if it is outside of the two.

### `lerp(from, to, amount)`

What lies between two numbers. `amount` 0 is the first, 1 the second and 0.5 the middle.

```ghost
import "ghost:math";

console.log(math.lerp(10, 20, 0.25)); // 12.5
```

### `smoothstep(low, high, value)`

From 0 to 1 while a value goes from `low` to `high`, slow at both ends.

### `distance(x1, y1, x2, y2): number`

How far two points are from each other. They can also be two lists.

```ghost
import "ghost:math";

console.log(math.distance([0, 0], [6, 8])); // 10
```

### `angle(x1, y1, x2, y2): number`

The direction from one point to another, in radians. They can also be two lists.

```ghost
import "ghost:math";

const turn = math.angle(0, 0, 0, 5);
console.log(math.degrees(turn)); // 90
```

### `degrees(radians)`

An angle in degrees.

### `radians(degrees)`

An angle in radians.

```ghost
import "ghost:math";

console.log(math.radians(180) == math.pi); // true
```

### `noise(x: number, y: number = 0): number`

A number from 0 to 1 that changes smoothly from place to place, and is always the same at the same place. It is what hills and clouds are made of.

### `sign(value)`

-1, 0 or 1: which side of zero a number is on.

## Rounding

### `round(value, places: number = 0)`

The nearest whole number, or the nearest with some decimals.

```ghost
import "ghost:math";

console.log(math.round(2.345, 1)); // 2.3
```

### `floor(value)`

The next whole number below.

### `ceil(value)`

The next whole number above.

### `truncate(value)`

Without its decimals.

### `abs(value)`

How far a number is from zero.

## Powers and roots

### `pow(base, exponent)`

A number to the power of another.

### `sqrt(value)`

The square root.

### `cbrt(value)`

The cube root.

### `square(value)`

A number times itself.

### `hypot(a, b)`

The long side of a triangle with a right angle.

```ghost
import "ghost:math";

console.log(math.hypot(3, 4)); // 5
```

### `reciprocal(value)`

One divided by a number.

### `exp(value)`

`math.e` to the power of a number.

### `exp2(value)`

Two to the power of a number.

### `expm1(value)`

`exp(value) - 1`, exact for small numbers.

### `log(value, base: number = e)`

The logarithm.

```ghost
import "ghost:math";

console.log(math.log(8, 2)); // 3
```

### `log2(value)`

The logarithm to base 2.

### `log10(value)`

The logarithm to base 10.

### `log1p(value)`

`log(1 + value)`, exact for small numbers.

## Angles

### `sin(radians)`

The sine: how far up a point on a circle is.

```ghost
import "ghost:math";

let time = 0;
const height = 20 + math.sin(time * 4) * 5; // up and down
console.log(height);                        // 20
```

### `cos(radians)`

The cosine: how far to the right a point on a circle is.

### `tan(radians)`

The tangent.

### `asin(value)`

The angle whose sine this is.

### `acos(value)`

The angle whose cosine this is.

### `atan(value)`

The angle whose tangent this is.

### `atan2(y, x)`

The direction of a point as seen from the corner at 0, 0. `y` comes first.

### `sinh(value)`

The hyperbolic sine.

### `cosh(value)`

The hyperbolic cosine.

### `tanh(value)`

The hyperbolic tangent.

### `asinh(value)`

The other way from `sinh()`.

### `acosh(value)`

The other way from `cosh()`.

### `atanh(value)`

The other way from `tanh()`.

## Asking

### `isClose(a, b, tolerance = 1e-9)`

Whether two numbers are the same but for what is lost in working them out.

```ghost
import "ghost:math";

console.log(0.1 + 0.2 == 0.3, math.isClose(0.1 + 0.2, 0.3)); // false true
```

### `isInteger(value)`

Whether it is a whole number.

### `isEven(value)`

Whether it is a whole number that can be halved.

### `isOdd(value)`

Whether it is a whole number that can't be halved.

### `isPositive(value)`

Whether it is above zero.

### `isNegative(value)`

Whether it is below zero.

### `isZero(value)`

Whether it is zero.

### `isFinite(value)`

Whether it is neither infinite nor `nan`.

### `isInfinite(value)`

Whether it is infinite.

### `isNaN(value)`

Whether it is `nan`.

### `isPrime(value: number): boolean`

Whether nothing but 1 and itself divides it.

## Many numbers

### `min(...values): number`

The smallest. This and the others here take numbers, or a list of them.

```ghost
import "ghost:math";

console.log(math.min(4, 2, 8), math.max([4, 2, 8])); // 2 8
```

### `max(...values): number`

The largest.

### `sum(...values): number`

All of them together.

### `product(...values): number`

All of them times each other.

### `mean(...values): number`

The average.

### `median(...values): number`

The one in the middle.

### `mode(...values): number`

The one that is there most often. The smallest, if there are several.

### `variance(...values): number`

How far they are spread.

### `standardDeviation(...values): number`

How far they usually are from the average.

### `sampleVariance(...values): number`

How far a whole is spread that these were picked from.

### `sampleStandardDeviation(...values): number`

How far a whole is from its average that these were picked from.

### `argmin(...values): number`

The position of the smallest.

### `argmax(...values): number`

The position of the largest.

### `cumulativeSum(...values): list`

The sum so far, at each of them.

```ghost
import "ghost:math";

console.log(math.cumulativeSum([1, 2, 3])); // [1, 3, 6]
```

### `cumulativeProduct(...values): list`

The product so far, at each of them.

### `percentile(values: list, percent: number): number`

The number that so many percent of them are below.

### `quantile(values: list, part: number): number`

The number that a part of them, from 0 to 1, is below.

### `sort(values: list, isDescending: boolean = false): list`

In order.

### `unique(...values): list`

Each one once.

### `gcd(...values): number`

The largest number that divides all of them.

### `lcm(...values): number`

The smallest number that all of them divide.

## Counting

### `factorial(value: number): number`

How many ways there are to put so many things in a row.

```ghost
import "ghost:math";

console.log(math.factorial(5)); // 120
```

### `combinations(n: number, k: number): number`

How many ways there are to pick `k` of `n` things.

### `permutations(n: number, k: number): number`

How many ways there are to pick `k` of `n` things, if their order matters.

## Making lists

### `arange(start: number, stop?: number, step: number = 1): list`

Numbers from `start` up to `stop`, without `stop`. With one argument they are from 0 up to that.

```ghost
import "ghost:math";

console.log(math.arange(4), math.arange(0, 1, 0.25)); // [0, 1, 2, 3] [0, 0.25, 0.5, 0.75]
```

### `linspace(start: number, stop: number, count: number): list`

So many numbers with the same space between them, with both ends.

### `zeros(rows: number, columns?: number): list`

A list of zeros, or rows of them.

### `ones(rows: number, columns?: number): list`

A list of ones, or rows of them.

### `full(rows: number, columns?: number, value: number): list`

A list of one number, or rows of it. The number comes last.

```ghost
import "ghost:math";

console.log(math.full(2, 3, 7)); // [[7, 7, 7], [7, 7, 7]]
```

### `identity(size: number): list`

The matrix that changes nothing.

### `reshape(values: list, rows: number, columns?: number): list`

The same numbers in other rows. One of the two can be -1, and is worked out.

### `flatten(...values): list`

All numbers in one list.

### `shape(values: list): list`

How many rows and columns there are.

### `transpose(matrix: list): list`

Its rows as columns.

## Vectors

### `norm(vector: list, order: number = 2): number`

How long a vector is.

### `normalize(vector: list): list`

The same direction, one long.

```ghost
import "ghost:math";

console.log(math.normalize([0, 5])); // [0, 1]
```

### `dot(a: list, b: list): number | list`

The dot product. With matrices it is their product.

### `cross(a: list, b: list): number | list`

The cross product.

### `outer(a: list, b: list): list`

Every number of one times every number of the other.

## Matrices

### `matmul(a: list, b: list): number | list`

The product of two matrices.

### `determinant(matrix: list): number`

How much a matrix makes an area larger.

### `inverse(matrix: list): list`

The matrix that undoes it.

### `solve(matrix: list, values: list): list`

What a matrix has to be multiplied by to give `values`.

### `trace(matrix: list): number`

The sum from its top left to its bottom right.

## Operators as functions

### `add(a, b)`

`a + b`.

### `subtract(a, b)`

`a - b`.

### `multiply(a, b)`

`a * b`.

### `divide(a, b)`

`a / b`.

### `mod(a, b)`

`a % b`: what is left over. It has the sign of `a`, so add `b` to keep a position on a map that goes round.

```ghost
const width = 5;
console.log(-1 % width, (-1 + width) % width); // -1 4
```

### `remainder(a, b)`

What is left over from the nearest multiple.

### `maximum(a, b)`

The larger of two. With lists, at each position.

### `minimum(a, b)`

The smaller of two. With lists, at each position.

### `copySign(value, sign)`

A number with the sign of another.

## Special functions

### `gamma(value)`

The gamma function.

### `logGamma(value)`

The logarithm of the gamma function.

### `erf(value)`

The error function.

### `erfc(value)`

`1 - erf(value)`, exact for large numbers.

## Fixed numbers

### `pi: number`

Half a turn: 3.14159…

### `tau: number`

A whole turn: 6.28318…

### `e: number`

2.71828…

### `phi: number`

The golden ratio: 1.61803…

### `sqrt2: number`

The square root of 2.

### `sqrtPi: number`

The square root of `pi`.

### `ln2: number`

The natural logarithm of 2.

### `ln10: number`

The natural logarithm of 10.

### `log2e: number`

The logarithm of `e` to base 2.

### `log10e: number`

The logarithm of `e` to base 10.

### `infinity: number`

Larger than any number.

### `nan: number`

What comes out where there is no answer. It isn't the same as itself.

### `epsilon: number`

The step from 1 to the next number.

### `largestInteger: number`

The largest whole number that is exact.

### `smallestInteger: number`

The smallest whole number that is exact.

### `largestNumber: number`

The largest number.

### `smallestNumber: number`

The smallest number above zero.
