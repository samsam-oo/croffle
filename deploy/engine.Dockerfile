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
# Rust, Node.js, and the vendor CLIs, without any application source or
# build output; the sources are bind-mounted read-only and compiled at run
# time. It is never the default target and never a production image.
#
# Vendor CLIs (installed by default). Each build argument is independent and
# must be 0 or 1; 0 leaves that CLI out:
#   docker build -f deploy/engine.Dockerfile -t croffle-engine:local \
#     --build-arg INSTALL_CODEX_CLI=0 --build-arg INSTALL_CLAUDE_CLI=0 .
# With 1 the build downloads the pinned official release on the machine that
# builds the image (no credentials are involved) and verifies it before
# installing. An image built with either contains third-party software you
# may not redistribute: keep it local and never push, publish, or share it.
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
# only the engine package is compiled (the app shell in native/ is not): the
# engine and `croffle`, the helper an AI CLI runs during a chat turn to use
# the bot's channel tools.
COPY Cargo.toml Cargo.lock ./
COPY engine engine
COPY native native
COPY node node
COPY proto proto

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release --package croffle-engine --bins \
    && install -D -m 0755 -t /out target/release/croffle-engine target/release/croffle

# Vendor CLIs. Produces /out/bin (for /usr/local/bin) and /out/opt (for /opt),
# plus /out/true and the empty directories under /out/state, which every image
# gets. With both INSTALL_* arguments 0 the CLI directories stay empty and
# nothing is downloaded or installed.
# Same Debian release as the runtime image, so the executable checks below
# run against the glibc the runtime has.
FROM rust:${RUST_VERSION}-slim-trixie AS vendor
ARG TARGETARCH

# Codex CLI (OpenAI, Apache-2.0): the standalone package that the official
# installer (https://chatgpt.com/codex/install.sh) installs, from the openai/codex
# GitHub release, checked against the SHA-256 pinned here (the asset digest
# in the release and in its codex-package_SHA256SUMS). Changing the version
# needs the matching digests for codex-package-<target>.tar.gz.
ARG INSTALL_CODEX_CLI=1
ARG CODEX_CLI_VERSION=0.179.0
ARG CODEX_CLI_SHA256_AMD64=415bdd1152999b6d54c36986fb8f0b6fcf0ed6dfd1fdeab6f3137273cf1eb3cf
ARG CODEX_CLI_SHA256_ARM64=2e03124a73bd05e332fca1d82beccdcdc05890ec3629fba919aa4044bec7d179

# Claude Code (Anthropic, proprietary): the native binary from Anthropic's
# release bucket, which the official installer (https://claude.ai/install.sh)
# also downloads, checked against the release manifest whose signature must
# come from the Claude Code release signing key pinned below by fingerprint
# (documented under "Binary integrity" at code.claude.com/docs/en/setup).
# Signed manifests exist from version 2.1.89 on.
ARG INSTALL_CLAUDE_CLI=1
ARG CLAUDE_CLI_VERSION=2.1.352

# Offline check of an installed CLI against what the engine relies on (its
# version and the flags and protocol it uses), run as the runtime user with
# a private home and no account; see the script.
COPY --chmod=0755 deploy/vendor-cli-check.sh /usr/local/libexec/vendor-cli-check.sh

RUN <<'EOF'
set -eu

for flag in "$INSTALL_CODEX_CLI" "$INSTALL_CLAUDE_CLI"; do
    case "$flag" in
        0 | 1) ;;
        *) echo "INSTALL_CODEX_CLI and INSTALL_CLAUDE_CLI must be 0 or 1" >&2; exit 1 ;;
    esac
done
install -d -m 0755 /out/bin /out/opt

# The runtime image (distroless cc-debian13) has glibc, libgcc, libstdc++,
# and CA certificates only.
check_libraries() {
    report=$(ldd "$1" 2>&1) || true
    case "$report" in
        *"statically linked"* | *"not a dynamic executable"*) return 0 ;;
    esac
    printf '%s\n' "$report" | awk '
        { n = split($1, part, "/"); lib = part[n] }
        /not found/ || lib !~ /^(linux-vdso\.so\.1|ld-linux-(x86-64|aarch64)\.so\.[12]|lib(c|m|dl|rt|pthread)\.so\.[0-9]+|libgcc_s\.so\.1|libstdc\+\+\.so\.6)$/ {
            print "not in the runtime image: " $0 > "/dev/stderr"
            bad = 1
        }
        END { exit bad }'
}

# The engine runs each CLI with BROWSER=true, so a sign-in never tries to
# open a browser; the distroless runtime image has no `true` of its own.
install -m 0755 /usr/bin/true /out/true
check_libraries /out/true
# /var/lib/croffle (root, 0755), and in it, both of the runtime user and
# 0700: CROFFLE_AI_HOME ai, with one profile directory per AI account, and
# ai.secrets, for the engine's generated encryption key. Docker copies the
# owner and mode of each into a fresh named volume mounted on it.
install -d -m 0755 /out/state/lib/croffle
install -d -o 65532 -g 65532 -m 0700 /out/state/croffle/ai /out/state/croffle/ai.secrets

if [ "$INSTALL_CODEX_CLI" = 0 ] && [ "$INSTALL_CLAUDE_CLI" = 0 ]; then
    exit 0
fi

case "${TARGETARCH:-}" in
    amd64)
        codex_target=x86_64-unknown-linux-musl
        codex_sha256=$CODEX_CLI_SHA256_AMD64
        claude_platform=linux-x64
        ;;
    arm64)
        codex_target=aarch64-unknown-linux-musl
        codex_sha256=$CODEX_CLI_SHA256_ARM64
        claude_platform=linux-arm64
        ;;
    *) echo "vendor CLIs support amd64 and arm64, not '${TARGETARCH:-}'" >&2; exit 1 ;;
esac

apt-get update
# gpg-agent serves the throwaway keyring; util-linux provides setpriv.
apt-get install -y --no-install-recommends curl gpg gpg-agent jq util-linux
work=$(mktemp -d)

fetch() {
    curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$2" "$1"
}

require() { # value, extended regex, message
    if ! printf '%s' "$1" | grep -Eqx "$2"; then
        echo "$3" >&2
        exit 1
    fi
}

verify_sha256() { # file, expected digest
    echo "$2  $1" | sha256sum --check --strict --quiet -
}

if [ "$INSTALL_CODEX_CLI" = 1 ]; then
    require "$CODEX_CLI_VERSION" '[0-9]+\.[0-9]+\.[0-9]+' \
        "CODEX_CLI_VERSION must be a release version such as 0.179.0"
    require "$codex_sha256" '[0-9a-f]{64}' \
        "CODEX_CLI_SHA256_AMD64 or _ARM64 must be the 64-hex SHA-256 of the package"
    asset="codex-package-$codex_target.tar.gz"
    fetch "https://github.com/openai/codex/releases/download/rust-v$CODEX_CLI_VERSION/$asset" "$work/$asset"
    verify_sha256 "$work/$asset" "$codex_sha256"
    # Kept whole: bin/codex finds its bundled rg and bwrap next to itself.
    install -d -m 0755 /out/opt/codex
    tar -xzf "$work/$asset" -C /out/opt/codex --no-same-owner
    chmod -R u=rwX,go=rX /out/opt/codex
    jq -e --arg v "$CODEX_CLI_VERSION" --arg t "$codex_target" \
        '.version == $v and .target == $t and .entrypoint == "bin/codex"' \
        /out/opt/codex/codex-package.json >/dev/null
    ln -s /opt/codex/bin/codex /out/bin/codex
    check_libraries /out/opt/codex/bin/codex
    sh /usr/local/libexec/vendor-cli-check.sh codex /out/opt/codex/bin/codex "$CODEX_CLI_VERSION"
fi

if [ "$INSTALL_CLAUDE_CLI" = 1 ]; then
    require "$CLAUDE_CLI_VERSION" '[0-9]+\.[0-9]+\.[0-9]+' \
        "CLAUDE_CLI_VERSION must be a release version such as 2.1.352"
    releases="https://downloads.claude.ai/claude-code-releases/$CLAUDE_CLI_VERSION"
    fetch https://downloads.claude.ai/keys/claude-code.asc "$work/claude-code.asc"
    fetch "$releases/manifest.json" "$work/manifest.json"
    fetch "$releases/manifest.json.sig" "$work/manifest.json.sig"
    GNUPGHOME="$work/gnupg"
    export GNUPGHOME
    install -d -m 0700 "$GNUPGHOME"
    gpg --batch --quiet --import "$work/claude-code.asc"
    gpg --batch --status-fd 3 --verify "$work/manifest.json.sig" "$work/manifest.json" \
        3>"$work/gpg-status"
    gpgconf --kill all
    # VALIDSIG ends with the primary key fingerprint of the signer.
    if ! grep -Eq '^\[GNUPG:\] VALIDSIG .* 31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE$' "$work/gpg-status"; then
        echo "manifest.json is not signed by the Claude Code release signing key" >&2
        exit 1
    fi
    checksum=$(jq -er --arg v "$CLAUDE_CLI_VERSION" --arg p "$claude_platform" \
        'select(.version == $v) | .platforms[$p].checksum' "$work/manifest.json")
    require "$checksum" '[0-9a-f]{64}' "manifest.json has no checksum for $claude_platform"
    fetch "$releases/$claude_platform/claude" "$work/claude"
    verify_sha256 "$work/claude" "$checksum"
    install -m 0755 "$work/claude" /out/bin/claude
    check_libraries /out/bin/claude
    sh /usr/local/libexec/vendor-cli-check.sh claude /out/bin/claude "$CLAUDE_CLI_VERSION"
fi

rm -rf "$work"
EOF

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
# Vendor CLIs, if any, as in the runtime image; the engine finds them on PATH.
COPY --from=vendor --chown=0:0 /out/opt/ /opt/
COPY --from=vendor --chown=0:0 /out/bin/ /usr/local/bin/
# Fails the build if a shared library Node.js needs is missing.
RUN node --version >/dev/null
WORKDIR /src
# Compose sets the host user; this default keeps the image off root.
USER 65532:65532

# Same Debian release as the builder, so the glibc the binary links matches.
FROM gcr.io/distroless/cc-debian13:nonroot

COPY --from=build /out/croffle-engine /out/croffle /usr/local/bin/
# The built web UI: root-owned and read-only for the runtime user, loaded
# once at startup.
COPY --from=web --chown=0:0 --chmod=u=rwX,go=rX /src/web/dist/ /usr/share/croffle/web/
ENV CROFFLE_WEB_ROOT=/usr/share/croffle/web
# Vendor CLIs, if any: root-owned and read-only for the runtime user.
COPY --from=vendor --chown=0:0 /out/opt/ /opt/
COPY --from=vendor --chown=0:0 /out/bin/ /usr/local/bin/
COPY --from=vendor --chown=0:0 --chmod=0755 /out/true /usr/bin/true
# AI account profiles (CLI logins) in ai, and the generated encryption key in
# ai.secrets. Only the runtime user may enter them; mount a persistent volume
# on each (deploy/compose.yaml does), or every login and the key are lost
# when the container is recreated. Each COPY creates empty directories inside
# one that already exists, so they get exactly this owner and mode.
COPY --from=vendor --chown=0:0 --chmod=0755 /out/state/lib/ /var/lib/
COPY --from=vendor --chown=65532:65532 --chmod=0700 /out/state/croffle/ /var/lib/croffle/
ENV CROFFLE_AI_HOME=/var/lib/croffle/ai

# The engine finds codex and claude on PATH; set it explicitly instead of
# relying on the base image's default.
ENV PATH=/usr/local/bin:/usr/bin:/bin
# Listen on all container interfaces; only the Compose network reaches it.
ENV BIND_ADDR=0.0.0.0:3000
EXPOSE 3000

# distroless "nonroot" user (uid/gid 65532); the engine never runs as root.
USER 65532:65532

HEALTHCHECK --interval=10s --timeout=5s --start-period=20s --retries=3 \
    CMD ["/usr/local/bin/croffle-engine", "healthcheck"]

ENTRYPOINT ["/usr/local/bin/croffle-engine"]
