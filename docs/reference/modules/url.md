# ghost:url

Takes addresses apart, and puts them together.

```ghost
import "ghost:url";

const { host, query } = url.parse("https://ghostlang.org/docs?page=2");
console.log(host, query.page); // ghostlang.org 2

console.log(url.build({ scheme: "https", host: "ghostlang.org", query: { search: "a & b" } }));
// https://ghostlang.org?search=a%20%26%20b
```

## Whole addresses

### `parse(address: string): map`

The parts of an address: `scheme`, `user`, `password`, `host`, `port`, `path`, `query` and `fragment`. One
that the address doesn't have isn't there, but `path` and `query` always are.

`query` is a map of strings. A name that is there several times has a list. `port` is a number. `path` and
`fragment` stay as they are written, because a `/` that is written as `%2F` parts no folders.

### `build(parts: map): string`

An address with these parts, which are named as in `parse()`. What has a meaning in an address is written
so that it has none. In `query` a list writes its name several times, and `null` leaves it out.

### `join(base: string, address: string): string`

Where a link leads that stands on the page at `base`.

```ghost
import "ghost:url";

console.log(url.join("https://ghostlang.org/docs/tour", "../install")); // https://ghostlang.org/install
```

## Parts of them

### `encode(text: string): string`

A text so that nothing in it has a meaning in an address.

```ghost
import "ghost:url";

console.log(url.encode("50% more/less")); // 50%25%20more%2Fless
```

### `decode(text: string): string`

The text that something like that stands for.
