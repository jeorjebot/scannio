# Common tasks. Run `just` to list them.

default:
    @just --list

# Build the workspace and run every test
check:
    cargo build --workspace
    cargo test --workspace

# Run every test
test:
    cargo test --workspace

# Clippy (advisory: upstream already has warnings, add none)
lint:
    cargo clippy --workspace --all-targets

# Release build of the interface and the command line
build:
    cargo build --release -p scannio-gui -p scannio-cli

# Open the interface on the first camera (external cameras come first)
gui *args: build
    RUST_LOG=${RUST_LOG:-info} ./target/release/scannio-gui {{args}}

# Open the interface without hardware
demo: build
    ./target/release/scannio-gui --demo

# List the cameras the system sees
devices: build
    ./target/release/scannio devices
