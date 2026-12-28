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
# Neither image contains a vendor CLI. Compose first runs the engine image
# with the installer entrypoint and no credentials. Only that service writes
# to the CLI volume; the engine mounts it read-only.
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

FROM rust:${RUST_VERSION}-slim-trixie AS rust-toolchain

FROM rust-toolchain AS build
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

# Both production and development include the installer and its verification
# tools on the same Debian release as the Rust builder.
FROM debian:trixie-slim AS base
# Docker gives a new named volume the owner and mode of its mount point.
# The installer writes as 65532; a development engine may read as any UID.
RUN install -d -o 65532 -g 65532 -m 0755 /opt/croffle/cli
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl gpg gpg-agent gpgconf gzip jq libstdc++6 passwd tar unzip util-linux \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 65532 croffle \
    && useradd --uid 65532 --gid 65532 --no-log-init --no-create-home \
        --shell /usr/sbin/nologin croffle
COPY --chmod=0755 deploy/install-cli.sh deploy/vendor-cli-check.sh /usr/local/libexec/
ARG TARGETARCH
ENV TARGETARCH=${TARGETARCH}

# Codex CLI (OpenAI, Apache-2.0): the standalone package that the official
# installer (https://chatgpt.com/codex/install.sh) installs, from the openai/codex
# GitHub release, checked against the SHA-256 pinned here (the asset digest
# in the release and in its codex-package_SHA256SUMS). Changing the version
# needs the matching digests for codex-package-<target>.tar.gz.
ENV CODEX_CLI_VERSION=0.180.0
ENV CODEX_CLI_SHA256_AMD64=2cb8bcc392ab7d5a18e767bbd7350fbd88d499ada25d6ba7baaf33dc10b70cb2
ENV CODEX_CLI_SHA256_ARM64=bb96fb69894e0047233cb116a231cb14048c48245dd3a78cc4133925e5c580d8

# Claude Code (Anthropic, proprietary): the native binary from Anthropic's
# release bucket, which the official installer (https://claude.ai/install.sh)
# also downloads, checked against the release manifest whose signature must
# come from the signing key pinned by fingerprint in install-cli.sh
# (documented under "Binary integrity" at code.claude.com/docs/en/setup).
ENV CLAUDE_CLI_VERSION=2.1.358

# Vault readers: pin the Linux release assets (ZIPs except for dcli).
# 1Password CLI: https://releases.1password.com/developers/cli/
ENV OP_CLI_VERSION=2.44.0
ENV OP_CLI_SHA256_AMD64=1a4ee124f17d306bb280916be7cb51b0ff897944f776f2110d2d19b05b54824c
ENV OP_CLI_SHA256_ARM64=8f16080e2a947bdc41b50c1169eb02c1b8a2aacda5a326ffbc67cc3833182c4a

# Dashlane: https://github.com/Dashlane/dashlane-cli/releases (raw dcli-linux-{x64,arm64})
ENV DCLI_CLI_VERSION=6.2652.0
ENV DCLI_CLI_SHA256_AMD64=e75dca1ecb421ea6e90353423ef027d35610e6d14f25eeafddf65dad2547c36e
ENV DCLI_CLI_SHA256_ARM64=d93f8c727fdb47564522382a4030f14903f7ada1ca2a811a479e508fd01df6a1

# Bitwarden Secrets Manager: https://github.com/bitwarden/sdk-sm/releases (GNU)
ENV BWS_CLI_VERSION=2.1.0
ENV BWS_CLI_SHA256_AMD64=ba8233c3a4aee5d43e3c73bbd04d99e9bc5aba13bbbfd06d89b073abe732b860
ENV BWS_CLI_SHA256_ARM64=18253757286e119d450133a87eb463bf8c1ce418ce24c834f4f250d60cba6f9e

# Bitwarden Password Manager: https://github.com/bitwarden/clients/releases (OSS)
ENV BW_CLI_VERSION=2026.11.2
ENV BW_CLI_SHA256_AMD64=c03ed7f6612a39e9850b53db9154358e301679a162b06f31acd428be3fa6bd88
ENV BW_CLI_SHA256_ARM64=77edb199cba34305152e1d145704d44d64e175870c67872a054ab4e041e48ebb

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
FROM base AS dev
RUN apt-get update \
    && apt-get install -y --no-install-recommends gcc libc6-dev \
    && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo
ENV PATH=${CARGO_HOME}/bin:${PATH}:/opt/croffle/cli/bin
COPY --from=rust-toolchain /usr/local/rustup/ ${RUSTUP_HOME}/
COPY --from=rust-toolchain /usr/local/cargo/bin/ ${CARGO_HOME}/bin/
COPY --from=node-runtime --chown=0:0 --chmod=0755 /usr/local/bin/node /usr/local/bin/node
WORKDIR /src
# Compose sets the host user; this default keeps the image off root.
USER 65532:65532
RUN node --version >/dev/null && cargo --version >/dev/null && rustc --version >/dev/null

FROM base
# Compose hides /usr/bin and /usr/sbin from the production engine. Keep
# the executable used for BROWSER=true and the engine binaries visible.
RUN install -m 0755 /usr/bin/true /usr/local/bin/true \
    && install -d -m 0755 /var/lib/croffle \
    && install -d -o 65532 -g 65532 -m 0700 /var/lib/croffle/ai /var/lib/croffle/ai.secrets
# Mount separate persistent volumes for CLI profiles and the generated key.
ENV CROFFLE_AI_HOME=/var/lib/croffle/ai

COPY --from=build /out/ /usr/local/bin/
# The built web UI: root-owned and read-only for the runtime user, loaded
# once at startup.
COPY --from=web --chown=0:0 --chmod=u=rwX,go=rX /src/web/dist/ /usr/share/croffle/web/
ENV CROFFLE_WEB_ROOT=/usr/share/croffle/web

# The engine finds codex and claude on PATH; set it explicitly instead of
# relying on the base image's default.
ENV PATH=/usr/local/bin:/usr/bin:/bin:/opt/croffle/cli/bin
# Listen on all container interfaces; only the Compose network reaches it.
ENV BIND_ADDR=0.0.0.0:3000
EXPOSE 3000

USER 65532:65532

HEALTHCHECK --interval=10s --timeout=5s --start-period=20s --retries=3 \
    CMD ["/usr/local/bin/croffle-engine", "healthcheck"]

ENTRYPOINT ["/usr/local/bin/croffle-engine"]
