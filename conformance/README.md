# Conformance suite

The same Ghost programs run against every implementation, and what they print is
compared. This is how "100% parity" is measured while Ghost moves from Go to
Rust (see [`RUST.md`](../RUST.md)).

```bash
go build -o target/ghost ./cmd
cargo run --release -p ghost-conformance -- --go target/ghost
cargo run --release -p ghost-conformance -- --go target/ghost ledger-values
cargo run --release -p ghost-conformance -- --go target/ghost --light

cargo build --release
cargo run --release -p ghost-conformance -- --rust target/release/ghost
```

The binary has to be called `ghost`, because Go's usage text prints the name it
was started under. The last argument is a filter on `file/case`. `--light` skips
the cases that exhaust memory or time on purpose.

- With `--go`, a case has to match what Go does, **including where Go is known
  to be wrong**. That keeps the record honest: if Go does not misbehave the way
  the ledger says, the run fails.
- With `--rust`, every case has to match the intended behaviour. A case that
  stops at something the Rust implementation does not have yet is counted as
  waiting instead of failing. `--waiting 100` makes the run fail unless exactly
  that many are, which is how CI notices a case that used to pass. `--list`
  names them, with what each one stopped at.

## A case

Cases live in `cases/*.cases`, many to a file:

```
=== reduce-counts-from-the-element-it-is-on [V12]
[10, 20, 30].reduce(function(total, n, i) {
	console.log(i)
	return total
})
--- out
1
2
--- go out
0
1
```

The program comes first. `[V12]` names the entry in the bug ledger (`RUST.md`
section 4) that explains why Go differs, and the `go` sections record what Go
does. A case without a ledger entry has no `go` sections: both implementations
have to agree.

| Section | Meaning |
|---|---|
| `--- out` | Standard output, exactly. Left out when there is none. |
| `--- err` | Standard error, exactly, without colour. |
| `--- fault type error at 2:8` | Only the kind and position. For new faults whose wording is not settled, and wording that belongs to a library or the operating system. The position is optional. |
| `--- exit 3` | The exit code, when it is not 0, or 1 with a report. |
| `--- go out`, `go err`, `go exit` | What Go does instead. |
| `--- go silent` | Go prints nothing and succeeds. |
| `--- go crashes`, `go hangs` | Go dies with a runtime error, or never answers. |
| `--- go varies` | Go's answer changes from run to run, so it is not checked. |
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

Write the program and run with `--go … --bless`: Go's answer is filled in. Read
it before committing. `--bless` never writes the intended behaviour of a ledger
case, only Go's side of it, and there is no `--bless` for Rust: a difference
there is a bug or a ledger entry.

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
