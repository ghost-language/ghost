SHELL := /bin/bash
SUITE := cargo run --release -p ghost-conformance --

.PHONY: run build test stress bench fmt lint check clean

run:
	cargo run --release -p ghost-cli

build:
	cargo build --release

# The tests of the crates, and the programs that Ghost is held to.
test: build
	cargo test
	$(SUITE) target/release/ghost

# The same programs with a collector that never rests, which shows what is freed too early.
stress:
	cargo build --release -p ghost-cli --features ghost-lang/stress --target-dir target/stress
	$(SUITE) target/stress/release/ghost

bench: build
	target/release/ghost-bench target/release/ghost

fmt:
	cargo fmt --all --check

lint:
	cargo clippy --all-targets -- -D warnings
	cargo clippy -p ghost-lang --no-default-features -- -D warnings

check: fmt lint test stress

clean:
	cargo clean
