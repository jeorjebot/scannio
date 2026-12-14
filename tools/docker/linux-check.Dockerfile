# Toolchain for building and testing scannio on Linux (`just check-linux`).
# clang is needed by the V4L2 bindings, which are generated at build time.
FROM rust:1-bookworm
RUN apt-get update \
 && apt-get install -y --no-install-recommends clang libclang-dev pkg-config \
 && rm -rf /var/lib/apt/lists/*
