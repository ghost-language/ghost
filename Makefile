SHELL := /bin/bash
SUITE := cargo run --release -p ghost-conformance --

.PHONY: run build test suite-all stress bench fmt lint check clean

run:
	cargo run --release -p ghost-cli

build:
	cargo build --release

# The tests of the crates, and the programs that Ghost is held to.
test: build
	cargo test
	$(SUITE) target/release/ghost

# The suite without machine code, and with machine code of everything that runs. `test` has it as it
# usually is, where only what runs often is compiled.
suite-all: build
	GHOST_MACHINE_CODE=off $(SUITE) target/release/ghost
	GHOST_MACHINE_CODE=eager $(SUITE) target/release/ghost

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

check: fmt lint test suite-all stress

clean:
	cargo clean
