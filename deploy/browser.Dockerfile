# syntax=docker/dockerfile:1

# Image of the bots' default browser (deploy/compose.browser.yaml):
# `croffle-browser` with agent-browser and Chromium, linux/amd64 and
# linux/arm64. Build from the repository root (.dockerignore keeps docs,
# build output, and secrets out):
#   docker build -f deploy/browser.Dockerfile -t croffle-browser:local .
#
# The image holds no profile: Chromium writes each bot's to the volume the
# Compose file mounts. The service has no key and takes requests only on the
# Unix socket /cache/croffle-browser/control.sock, which it shares with the
# engine.

ARG RUST_VERSION=1.99.1

FROM rust:${RUST_VERSION}-slim-trixie AS build
WORKDIR /src

# Every workspace member must be present for Cargo to load the workspace;
# only the browser service of the node package is compiled.
COPY Cargo.toml Cargo.lock ./
COPY engine engine
COPY native native
COPY node node
COPY proto proto

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release --package croffle-node \
        --features browser-service --bin croffle-browser \
    && install -D -m 0755 -t /out target/release/croffle-browser

# agent-browser (Vercel, Apache-2.0): the native binary from its GitHub
# release, checked against the asset digest published there. Update both
# digests, the licenses and the bundled axe-core source link together.
FROM scratch AS agent-browser-amd64
ADD --checksum=sha256:5eff2baaabb337ec728e4571ccfb228ad1fb6babce529fcaf7a6062fcdec6087 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.45.0/agent-browser-linux-x64 /agent-browser

FROM scratch AS agent-browser-arm64
ADD --checksum=sha256:dcdab91ae7ce8ee3bd6a189e3e5ce41b8f713e4b07c25cb18506b984960cd224 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.45.0/agent-browser-linux-arm64 /agent-browser

FROM agent-browser-${TARGETARCH} AS agent-browser

# The native binary embeds axe.min.js. Keep its MPL and third-party notices
# alongside agent-browser's own license, for either architecture.
ADD --checksum=sha256:014bb31e83d5c2e76aea1cc6e82217346ab41362f32cb355ad0f5c10aa0aeaff \
    https://raw.githubusercontent.com/vercel-labs/agent-browser/v0.45.0/LICENSE /licenses/LICENSE
ADD --checksum=sha256:af175b9d96ee93c21a036152e1b905b0b95304d4ae8c2c921c7609100ba8df7e \
    https://raw.githubusercontent.com/vercel-labs/agent-browser/v0.45.0/cli/src/native/a11y/LICENSE-axe-core.txt /licenses/LICENSE-axe-core.txt
ADD --checksum=sha256:cadf92d5df0bf94bb4d74f906d5207f6198923e4f96aff0b6793d793f5f80e77 \
    https://raw.githubusercontent.com/vercel-labs/agent-browser/v0.45.0/cli/src/native/a11y/LICENSE-axe-core-THIRD-PARTY.txt /licenses/LICENSE-axe-core-THIRD-PARTY.txt
COPY <<EOF /licenses/NOTICE
agent-browser includes an unmodified build of axe-core 4.12.1.
Copyright (c) 2015 - 2026 Deque Systems, Inc.
Source code under MPL-2.0: https://github.com/dequelabs/axe-core/tree/v4.12.1
EOF

# Dokploy cannot supply a host-side profile. Compile the same allowlist for
# the target ABI, without shipping Python or a policy compiler in the image.
FROM debian:trixie-slim AS seccomp
RUN apt-get update && apt-get install -y --no-install-recommends python3-seccomp
COPY deploy/browser/compile-seccomp.py deploy/browser/seccomp.json /
RUN python3 /compile-seccomp.py < /seccomp.json > /browser-seccomp.bpf

# Same Debian release as the builder, so the glibc the binary links matches.
FROM debian:trixie-slim

# Chromium comes from Debian, which builds it for both architectures (Chrome
# for Testing has no linux/arm64 build) and ships its security updates. Its
# version is not pinned, since Debian removes superseded ones: rebuild with
# `build --no-cache --pull browser` to update it. The setuid sandbox helper
# (chromium-sandbox) is left out: the container forbids gaining privileges,
# and Chromium uses its user namespace sandbox instead. The fonts cover
# Latin, Chinese, Japanese, Korean, and emoji. DejaVu is what fontconfig
# takes for `system-ui` and `sans-serif`; without it both are monospace.
RUN set -eux; \
    apt-get update; \
    apt-get install -y --no-install-recommends \
        ca-certificates chromium fonts-dejavu-core fonts-liberation \
        fonts-noto-cjk fonts-noto-color-emoji; \
    rm -rf /var/lib/apt/lists/*; \
    groupadd --gid 65532 croffle; \
    useradd --uid 65532 --gid 65532 --no-create-home \
        --home-dir /home/croffle --shell /usr/sbin/nologin croffle; \
    install -d -m 0755 /cache /var/lib/croffle-node; \
    install -d -o 65532 -g 65532 -m 0700 \
        /cache/croffle-browser /home/croffle /var/lib/croffle-node/profiles

# COPY --chmod=0644 can create missing parents without directory search
# permission. Let the unprivileged browser read the policy and notices.
RUN install -d -m 0755 /etc/chromium/policies/managed /usr/share/croffle \
        /usr/share/doc/croffle-browser /usr/share/doc/agent-browser

COPY --from=build /out/croffle-browser /usr/local/bin/
COPY --from=agent-browser --chown=0:0 --chmod=0755 /agent-browser /usr/local/bin/agent-browser
COPY --chown=0:0 --chmod=0755 deploy/browser/chromium.sh /usr/local/bin/croffle-chromium
# No local files, downloads, or file dialogs, whoever drives the browser.
COPY --chown=0:0 --chmod=0644 deploy/browser/policy.json /etc/chromium/policies/managed/croffle.json

# Only Dokploy starts the service through setpriv. In regular Compose,
# Docker applies deploy/browser/seccomp.json before the entrypoint runs.
COPY --from=seccomp --chown=0:0 --chmod=0644 /browser-seccomp.bpf /usr/share/croffle/browser-seccomp.bpf
COPY --chown=0:0 --chmod=0644 node/LICENSE /usr/share/doc/croffle-browser/LICENSE
COPY --from=agent-browser --chown=0:0 --chmod=0644 /licenses/* /usr/share/doc/agent-browser/
COPY <<EOF /usr/share/doc/croffle-browser/NOTICE
croffle-browser is licensed under Apache-2.0.
The seccomp filter is compiled from a profile adapted from Moby's
Apache-2.0 default profile
(https://github.com/moby/profiles/tree/9ee3204f0d0c) with three additional
rules marked "croffle:" for Chromium's sandbox.
EOF

# Docker copies the owner and mode of /cache/croffle-browser and of the
# profile directory into a fresh named volume mounted there.
# CROFFLE_BROWSER_PLATFORM is the desktop the browser presents to sites:
# linux, windows, or macos. Chromium does not start with another value. Only
# linux is true here: checks such as Cloudflare's refuse the others.
ENV HOME=/home/croffle \
    CROFFLE_AGENT_BROWSER=/usr/local/bin/agent-browser \
    CROFFLE_BROWSER_PROFILES=/var/lib/croffle-node/profiles \
    CROFFLE_BROWSER_PLATFORM=linux \
    AGENT_BROWSER_EXECUTABLE_PATH=/usr/local/bin/croffle-chromium

USER 65532:65532

# Fails the build if a binary does not start or is not the pinned version.
RUN set -eux; \
    /usr/bin/setpriv --seccomp-filter /usr/share/croffle/browser-seccomp.bpf \
        -- /usr/local/bin/croffle-browser --version; \
    test "$(agent-browser --version)" = 'agent-browser 0.45.0'; \
    croffle-chromium --version

ENTRYPOINT ["/usr/local/bin/croffle-browser"]
