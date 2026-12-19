# syntax=docker/dockerfile:1

# Engine image. Build from the repository root so the whole Cargo workspace
# is available; .dockerignore keeps everything except the workspace out:
#   docker build -f deploy/engine.Dockerfile -t croffle-engine:local .

ARG RUST_VERSION=1.99.1

FROM rust:${RUST_VERSION}-slim-trixie AS build
WORKDIR /src

# Every workspace member must be present for Cargo to load the workspace.
COPY Cargo.toml Cargo.lock ./
COPY engine engine
COPY node node
COPY proto proto

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release --package croffle-engine \
    && install -D -m 0755 target/release/croffle-engine /out/croffle-engine

# Same Debian release as the builder, so the glibc the binary links matches.
FROM gcr.io/distroless/cc-debian13:nonroot

COPY --from=build /out/croffle-engine /usr/local/bin/croffle-engine

# Listen on all container interfaces; only the Compose network reaches it.
ENV BIND_ADDR=0.0.0.0:3000
EXPOSE 3000

# distroless "nonroot" user (uid/gid 65532); the engine never runs as root.
USER 65532:65532

HEALTHCHECK --interval=10s --timeout=5s --start-period=20s --retries=3 \
    CMD ["/usr/local/bin/croffle-engine", "healthcheck"]

ENTRYPOINT ["/usr/local/bin/croffle-engine"]
