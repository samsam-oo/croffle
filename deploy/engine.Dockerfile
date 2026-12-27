# syntax=docker/dockerfile:1

# Engine image. Build from the repository root so the whole Cargo workspace
# and the web UI sources are available; .dockerignore keeps everything else
# (docs, build output, dependencies, secrets) out:
#   docker build -f deploy/engine.Dockerfile -t croffle-engine:local .
#
# The image serves the production web UI, built here from the pnpm lockfile,
# at / and /assets/ from CROFFLE_WEB_ROOT.
#
# The `dev` target is the toolchain image for `pnpm dev` (deploy/compose.dev.yaml):
# Rust and Node.js, without any application source or build output; the
# sources are bind-mounted read-only and compiled at run time. It is never
# the default target and never a production image.
#
# No image contains a vendor CLI. Compose runs the `ai-clis` target once
# before the engine to install verified releases on a dedicated volume.
# The engine mounts it read-only; only the installer gets the download tools.
# The image holds no credentials: each AI account signs in through its CLI
# from the app, and the CLI keeps its login in that account's profile
# directory under CROFFLE_AI_HOME (a persistent volume in deploy/compose.yaml).
# Nor does it hold the engine's encryption key, which comes from
# CROFFLE_SECRET_KEY at run time or is generated on first start into
# /var/lib/croffle/ai.secrets (a second persistent volume).

ARG RUST_VERSION=1.99.1
ARG NODE_VERSION=24
ARG PNPM_VERSION=12.14.0

# Web UI. Its output is the same on every architecture, so it is built on
# the build platform. The frozen lockfile pins every package; no install
# script runs that the workspace does not allow.
FROM --platform=$BUILDPLATFORM node:${NODE_VERSION}-trixie-slim AS web
ARG PNPM_VERSION
WORKDIR /src
ENV CI=true
RUN npm install --global --no-audit --no-fund "pnpm@${PNPM_VERSION}"
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY web/package.json web/
RUN pnpm install --frozen-lockfile
# The TypeScript protocol types are generated from proto/ during the build.
COPY proto proto
COPY web web
RUN pnpm --dir web run build

FROM rust:${RUST_VERSION}-slim-trixie AS build
WORKDIR /src

# Every workspace member must be present for Cargo to load the workspace;
# build the engine and its channel-only helper, not the node CLI.
COPY Cargo.toml Cargo.lock ./
COPY engine engine
COPY native native
COPY node node
COPY proto proto

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release --package croffle-engine --bins \
    && install -D -m 0755 -t /out target/release/croffle-engine target/release/croffle-channel \
    && ln -s croffle-channel /out/croffle

# Docker gives a new named volume the owner and mode of its mount point.
# The installer writes as 65532; a development engine may read as any UID.
FROM debian:trixie-slim AS layout
RUN install -d -o 65532 -g 65532 -m 0755 /opt/croffle/cli

# One-shot installer. Check the CLIs on the same Debian release as the
# distroless engine, with no access to the engine's credentials or profiles.
FROM layout AS ai-clis
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl gpg gpg-agent gpgconf gzip jq libstdc++6 passwd tar util-linux \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 65532 croffle \
    && useradd --uid 65532 --gid 65532 --no-log-init --no-create-home \
        --home-dir /tmp --shell /usr/sbin/nologin croffle
COPY --chmod=0755 deploy/install-ai-clis.sh deploy/vendor-cli-check.sh /usr/local/libexec/
ARG TARGETARCH
ENV TARGETARCH=${TARGETARCH}
ENV HOME=/tmp

# Codex CLI (OpenAI, Apache-2.0): the standalone package that the official
# installer (https://chatgpt.com/codex/install.sh) installs, from the openai/codex
# GitHub release, checked against the SHA-256 pinned here (the asset digest
# in the release and in its codex-package_SHA256SUMS). Changing the version
# needs the matching digests for codex-package-<target>.tar.gz.
ENV CODEX_CLI_VERSION=0.179.0
ENV CODEX_CLI_SHA256_AMD64=415bdd1152999b6d54c36986fb8f0b6fcf0ed6dfd1fdeab6f3137273cf1eb3cf
ENV CODEX_CLI_SHA256_ARM64=2e03124a73bd05e332fca1d82beccdcdc05890ec3629fba919aa4044bec7d179

# Claude Code (Anthropic, proprietary): the native binary from Anthropic's
# release bucket, which the official installer (https://claude.ai/install.sh)
# also downloads, checked against the release manifest whose signature must
# come from the signing key pinned by fingerprint in install-ai-clis.sh
# (documented under "Binary integrity" at code.claude.com/docs/en/setup).
ENV CLAUDE_CLI_VERSION=2.1.352

USER 65532:65532
ENTRYPOINT ["/usr/local/libexec/install-ai-clis.sh"]

# Empty directories for the engine's private volumes, not the installer.
FROM layout AS state
RUN install -d -m 0755 /out/state/lib/croffle \
    && install -d -o 65532 -g 65532 -m 0700 /out/state/croffle/ai /out/state/croffle/ai.secrets

# Node.js for the development watcher (scripts/dev-engine.mjs); only its
# executable is used. Same Debian release as the dev image, so the shared
# libraries it links (glibc, libgcc, libstdc++) are the ones the dev image has.
FROM node:${NODE_VERSION}-trixie-slim AS node-runtime

# Development toolchain for `pnpm dev` (deploy/compose.dev.yaml builds it with
# `target: dev`). The Rust image's toolchain (rustup in /usr/local/rustup,
# proxies in /usr/local/cargo/bin) is readable and executable by any user, so
# the container runs as the host user; Compose points CARGO_HOME and
# CARGO_TARGET_DIR at a private cache mount, so nothing here is written at
# run time. No application source is copied: Compose bind-mounts it.
FROM rust:${RUST_VERSION}-slim-trixie AS dev
COPY --from=node-runtime --chown=0:0 --chmod=0755 /usr/local/bin/node /usr/local/bin/node
COPY --from=layout --chown=65532:65532 --chmod=0755 /opt/croffle/ /opt/croffle/
ENV PATH=${PATH}:/opt/croffle/cli/bin
# Fails the build if a shared library Node.js needs is missing.
RUN node --version >/dev/null
WORKDIR /src
# Compose sets the host user; this default keeps the image off root.
USER 65532:65532

# Same Debian release as the builder, so the glibc the binary links matches.
FROM gcr.io/distroless/cc-debian13:nonroot

COPY --from=build /out/ /usr/local/bin/
# The built web UI: root-owned and read-only for the runtime user, loaded
# once at startup.
COPY --from=web --chown=0:0 --chmod=u=rwX,go=rX /src/web/dist/ /usr/share/croffle/web/
ENV CROFFLE_WEB_ROOT=/usr/share/croffle/web
COPY --from=layout --chown=65532:65532 --chmod=0755 /opt/croffle/ /opt/croffle/
# Sign-in runs with BROWSER=true. Check the executable in distroless itself.
COPY --from=layout --chown=0:0 --chmod=0755 /usr/bin/true /usr/bin/true
RUN ["/usr/bin/true"]
# AI account profiles (CLI logins) in ai, and the generated encryption key in
# ai.secrets. Only the runtime user may enter them; mount a persistent volume
# on each (deploy/compose.yaml does), or every login and the key are lost
# when the container is recreated. Each COPY creates empty directories inside
# one that already exists, so they get exactly this owner and mode.
COPY --from=state --chown=0:0 --chmod=0755 /out/state/lib/ /var/lib/
COPY --from=state --chown=65532:65532 --chmod=0700 /out/state/croffle/ /var/lib/croffle/
ENV CROFFLE_AI_HOME=/var/lib/croffle/ai

# The engine finds codex and claude on PATH; set it explicitly instead of
# relying on the base image's default.
ENV PATH=/usr/local/bin:/usr/bin:/bin:/opt/croffle/cli/bin
# Listen on all container interfaces; only the Compose network reaches it.
ENV BIND_ADDR=0.0.0.0:3000
EXPOSE 3000

# distroless "nonroot" user (uid/gid 65532); the engine never runs as root.
USER 65532:65532

HEALTHCHECK --interval=10s --timeout=5s --start-period=20s --retries=3 \
    CMD ["/usr/local/bin/croffle-engine", "healthcheck"]

ENTRYPOINT ["/usr/local/bin/croffle-engine"]
