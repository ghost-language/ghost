# Benchmarks

Programs that do what games do, each written in Ghost, Lua, PHP and JavaScript. The
target in [`RUST.md`](../RUST.md) is that none of the first eight takes more than twice as
long as Lua 5.4.

```bash
cargo build --release
target/release/ghost-bench target/release/ghost          # eight short programs
target/release/ghost-bench target/release/ghost --long   # seventeen that take longer
```

Name several binaries to compare them. Times are for whole processes, best of
five, and every interpreter has to print the same answer. Those that are not
installed are left out.

On a 4-core Linux virtual machine, in milliseconds, with PHP 8.3, Node 22 and LuaJIT 2.1.
*Before* is Ghost as it was before it had machine code.

| Program | Ghost before | Ghost now | Lua 5.4 | LuaJIT | PHP 8 | PHP with its JIT | Node |
|---|---|---|---|---|---|---|---|
| `allocation` | 36 | **12** | 75 | 1.8 | 34 | 42 | 29 |
| `calls` | 51 | **16** | 50 | 7.0 | 43 | 36 | 33 |
| `collisions` | 19 | **9.5** | 14 | 2.5 | 22 | 34 | 28 |
| `entities` | 23 | **8.0** | 21 | 3.2 | 20 | 28 | 31 |
| `grid` | 15 | **6.8** | 11 | 3.1 | 15 | 26 | 30 |
| `native` | 37 | **12** | 29 | 10 | 29 | 37 | 38 |
| `particles` | 69 | **24** | 103 | 30 | 56 | 46 | 47 |
| `text` | 29 | **18** | 40 | 16 | 17 | 31 | 33 |

And those with `--long`:

| Program | Ghost before | Ghost now | Lua 5.4 | LuaJIT | PHP 8 | PHP with its JIT | Node |
|---|---|---|---|---|---|---|---|
| `allocation` | 359 | **95** | 756 | 8.5 | 296 | 203 | 39 |
| `callbacks` | 145 | **76** | 103 | 23 | 120 | 124 | 56 |
| `calls` | 549 | **162** | 554 | 86 | 386 | 172 | 113 |
| `closures` | 76 | **32** | 61 | 11 | 80 | 60 | 35 |
| `collisions` | 340 | **63** | 273 | 19 | 281 | 227 | 49 |
| `entities` | 399 | **50** | 393 | 36 | 242 | 89 | 45 |
| `grid` | 225 | **42** | 182 | 32 | 157 | 68 | 46 |
| `jsons` | 181 | **134** | – | – | 122 | 138 | 104 |
| `mandel` | 219 | **31** | 245 | 22 | 281 | 111 | 52 |
| `native` | 354 | **105** | 286 | 93 | 210 | 150 | 144 |
| `nbody` | 400 | **41** | 389 | 34 | 370 | 107 | 49 |
| `particles` | 719 | **144** | 1033 | 300 | 483 | 235 | 111 |
| `sieve` | 344 | **104** | 189 | 68 | 237 | 159 | 159 |
| `sorting` | 542 | **271** | 440 | 331 | 985 | 768 | 330 |
| `strings` | 893 | **641** | – | – | 1092 | 1079 | 1947 |
| `text` | 264 | **158** | 400 | 144 | 99 | 105 | 61 |
| `words` | 110 | **61** | 55 | 38 | 35 | 48 | 74 |

Node takes 27 ms to start and Ghost 4 ms, which is in all of these.

## Pauses

The programs in `pauses/` are for measuring the longest interruption rather than
the total. Each builds a large world and defines `frame(n)`, which the host calls
over and over while timing the collector. `RUST.md` has the results, under
*Performance*.
