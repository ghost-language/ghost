# Benchmarks

Eight programs, each written in Ghost and in Lua, that do what games do. The
target in [`RUST.md`](../RUST.md) is that none of them takes more than twice as
long as Lua 5.4.

```bash
cargo build --release
target/release/ghost-bench target/release/ghost
```

Name several binaries to compare them. Times are for whole processes, best of
five, and every interpreter has to print the same answer. Lua is left out when
it is not installed.

On a 4-core Linux virtual machine:

| Program | Ghost 1.0 | Lua 5.4 | |
|---|---|---|---|
| `allocation` | 46 ms | 96 ms | 0.5× |
| `calls` | 68 ms | 77 ms | 0.9× |
| `collisions` | 35 ms | 24 ms | 1.4× |
| `entities` | 36 ms | 37 ms | 1.0× |
| `grid` | 27 ms | 20 ms | 1.3× |
| `native` | 48 ms | 38 ms | 1.3× |
| `particles` | 86 ms | 123 ms | 0.7× |
| `text` | 34 ms | 57 ms | 0.6× |

## Pauses

The programs in `pauses/` are for measuring the longest interruption rather than
the total. Each builds a large world and defines `frame(n)`, which the host calls
over and over while timing the collector. `RUST.md` has the results, under
*Performance*.
