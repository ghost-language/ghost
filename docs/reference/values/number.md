# number

A whole number, or one with decimals.

```ghost
const price = 3.75;
console.log(price.round(), price.floor(), price.clamp(0, 2)); // 4 3 2
```

A whole number stays exact as long as what is done to it gives one. `7 / 2` is `3.5`, and `%` is what is
left over. `ghost:math` has everything beyond these.

## Rounding

### `round(places: number = 0): number`

The nearest whole number, or the nearest with some decimals.

```ghost
console.log(3.14159.round(2)); // 3.14
```

### `floor(): number`

The next whole number below.

### `ceil(): number`

The next whole number above.

## Working out

### `abs(): number`

How far it is from zero.

### `pow(exponent: number): number`

Itself to the power of another.

```ghost
console.log(2.pow(10)); // 1024
```

### `clamp(low: number, high: number): number`

Itself, or the nearer end if it is outside of the two.

```ghost
const health = 130;
console.log(health.clamp(0, 100)); // 100
```

## Asking

### `isInteger(): boolean`

Whether it is a whole number.

### `isEven(): boolean`

Whether it is a whole number that can be halved.

### `isOdd(): boolean`

Whether it is a whole number that can't be halved.

### `isPositive(): boolean`

Whether it is above zero.

### `isNegative(): boolean`

Whether it is below zero.

### `isZero(): boolean`

Whether it is zero.

### `isFinite(): boolean`

Whether it is neither infinite nor `math.nan`.

### `isInfinite(): boolean`

Whether it is infinite.

### `isNaN(): boolean`

Whether it is `math.nan`, which is what comes out where there is no answer.

## Turning into something else

### `toString(): string`

The number as text.
