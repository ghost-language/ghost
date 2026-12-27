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

TABLES
## Pauses

The programs in `pauses/` are for measuring the longest interruption rather than
the total. Each builds a large world and defines `frame(n)`, which the host calls
over and over while timing the collector. `RUST.md` has the results, under
*Performance*.
