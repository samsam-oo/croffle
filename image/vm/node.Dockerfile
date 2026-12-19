# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
#
# Builds the croffle-node release binary for the VM bundle with the same Rust
# toolchain and Debian release as deploy/engine.Dockerfile, so the binary
# links the glibc of Debian 13. Used by `image/build.sh artifacts`, which
# runs it on an export of one git commit:
#   docker build -f image/vm/node.Dockerfile --output type=local,dest=<dir> <export>

ARG RUST_VERSION=1.99.1

FROM rust:${RUST_VERSION}-slim-trixie AS build
WORKDIR /src

# Every workspace member must be present for Cargo to load the workspace;
# only the node package is built, so neither the AGPL engine nor the app
# shell in native/ is compiled into or linked with the binary.
COPY Cargo.toml Cargo.lock ./
COPY engine engine
COPY native native
COPY node node
COPY proto proto

RUN cargo build --locked --release --package croffle-node \
    && install -D -m 0755 target/release/croffle-node /out/croffle-node

FROM scratch
COPY --from=build /out/croffle-node /croffle-node
