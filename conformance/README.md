# Conformance suite

Ghost programs and what they print. Up to commit `c9b6eda` they ran against the Go
implementation as well, which is where the answers come from (see
[`RUST.md`](../RUST.md) section 7). They now belong to Ghost as it is written in
Rust.

```bash
cargo build --release
cargo run --release -p ghost-conformance -- target/release/ghost
cargo run --release -p ghost-conformance -- target/release/ghost ledger-values
cargo run --release -p ghost-conformance -- target/release/ghost --light
```

The last argument is a filter on `file/case`. `--light` skips the cases that
exhaust memory or time on purpose.

## A case

Cases live in `cases/*.cases`, many to a file:

```
=== reduce-counts-from-the-element-it-is-on [V12]
[10, 20, 30].reduce(function(total, n, i) {
	console.log(i);
	return total;
});
--- out
1
2
```

The program comes first. `[V12]` names the entry in the bug ledger (`RUST.md`
section 4) that the case keeps fixed.

| Section | Meaning |
|---|---|
| `--- out` | Standard output, exactly. Left out when there is none. |
| `--- err` | Standard error, exactly, without colour. |
| `--- fault type error at 2:8` | Only the kind and position. For new faults whose wording is not settled, and wording that belongs to a library or the operating system. The position is optional. |
| `--- exit 3` | The exit code, when it is not 0, or 1 with a report. |
| `--- windows out` | What it prints on Windows instead, only where a path is written with `\` |
| `+++ sub/a.gs` | Another file beside the program. |
| `--- copy examples` | Start from a copy of a directory of this repository. |
| `--- args -t main.gs a` | The command line. `main.gs` alone by default. |
| `--- stdin` | What to type. |
| `--- request POST /path body` | Send this once the program is serving, and add the answer to the output. |
| `--- heavy` | Exhausts memory or time on purpose. |
| `--- note …` | Why the case is the way it is. |

`(no newline)` after `out` or `err` means the last line does not end. In a
program, `{{repeat 3 x}}` becomes `xxx`, `{{port}}` a free port and
`{{busy-port}}` a taken one. In output, the scratch directory reads `<dir>`,
durations `<time>`, and the version `<version>`.

## Adding cases

Write the program and run with `--bless`: Ghost's answer is filled in. It rewrites
the answer of every case that ran, so give a filter, and read what changed before
committing: a changed answer is a decision or a bug.

Avoid printing the last digits of `sin`, `exp` and the like. They belong to the
platform. Round first.

## Where the cases came from

| Files | Source |
|---|---|
| `ledger-*` | One or more cases for every entry in the bug ledger, by hand |
| `module-arguments`, `method-arguments` | Every function and method called wrongly |
| `math`, `dates`, `files`, `command-line`, `values`, `memory` | By hand |
| `documentation` | Snippets on the site and in this repository's documents that run on their own |
| `examples` | `examples/` |
| The rest | The programs inside the Go tests, one file per Go test file |

Not covered: the embedding API, colour, the line editor and its history, and `console.clear`.
