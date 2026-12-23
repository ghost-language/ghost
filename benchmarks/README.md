# Benchmarks

Eight programs, each written in Ghost and in Lua, that do what games do. The
target in [`RUST.md`](../RUST.md) is that none of them takes more than twice as
long as Lua 5.4.

```bash
go build -o target/ghost ./cmd
cargo run --release -p ghost-conformance --bin ghost-bench -- target/ghost
```

Name several binaries to compare them. Times are for whole processes, best of
five, and every interpreter has to print the same answer. Lua is left out when
it is not installed.

Go Ghost `1.0.0-beta.3`, best of three, on a 4-core Linux virtual machine:

| Program | Go Ghost | Lua 5.4 | |
|---|---|---|---|
| `allocation` | 607 ms | 73 ms | 8.4× |
| `calls` | 1,672 ms | 53 ms | 31.6× |
| `collisions` | 345 ms | 15 ms | 22.6× |
| `entities` | 229 ms | 33 ms | 6.9× |
| `grid` | 263 ms | 16 ms | 16.7× |
| `native` | 600 ms | 36 ms | 16.5× |
| `particles` | 887 ms | 131 ms | 6.8× |
| `text` | 113 ms | 52 ms | 2.2× |

## Pauses

The programs in `pauses/` are for measuring the longest interruption rather than
the total. Each builds a large world and defines `frame(n)`, which the host calls
over and over while timing the collector. `RUST.md` has the first results, under
*Memory*.
