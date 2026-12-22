# syntax=docker/dockerfile:1

# Browser node image for deploy/compose.browser.yaml: `croffle-node` with
# agent-browser and Chromium, linux/amd64 and linux/arm64. Build from the
# repository root (.dockerignore keeps docs, build output, and secrets out):
#   docker build -f deploy/browser.Dockerfile -t croffle-browser:local .
#
# The image holds no key and no profile: pairing writes the node key, and
# Chromium each bot's profile, to the volumes the Compose file mounts.

ARG RUST_VERSION=1.99.1

FROM rust:${RUST_VERSION}-slim-trixie AS build
WORKDIR /src

# Every workspace member must be present for Cargo to load the workspace;
# only the node package is compiled.
COPY Cargo.toml Cargo.lock ./
COPY engine engine
COPY native native
COPY node node
COPY proto proto

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release --package croffle-node --bin croffle-node \
    && install -D -m 0755 -t /out target/release/croffle-node

# agent-browser (Vercel, Apache-2.0): the native binary from its GitHub
# release, checked against the asset digest published there. Changing the
# version needs both digests.
FROM scratch AS agent-browser-amd64
ADD --checksum=sha256:5eff2baaabb337ec728e4571ccfb228ad1fb6babce529fcaf7a6062fcdec6087 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.45.0/agent-browser-linux-x64 /agent-browser

FROM scratch AS agent-browser-arm64
ADD --checksum=sha256:dcdab91ae7ce8ee3bd6a189e3e5ce41b8f713e4b07c25cb18506b984960cd224 \
    https://github.com/vercel-labs/agent-browser/releases/download/v0.45.0/agent-browser-linux-arm64 /agent-browser

FROM agent-browser-${TARGETARCH} AS agent-browser

# Same Debian release as the builder, so the glibc the binary links matches.
FROM debian:trixie-slim

# Chromium comes from Debian, which builds it for both architectures (Chrome
# for Testing has no linux/arm64 build) and ships its security updates. Its
# version is not pinned, since Debian removes superseded ones: rebuild with
# `build --no-cache --pull browser` to update it. The setuid sandbox helper
# (chromium-sandbox) is left out: the container forbids gaining privileges,
# and Chromium uses its user namespace sandbox instead. The fonts cover
# Latin, Chinese, Japanese, Korean, and emoji.
RUN set -eux; \
    apt-get update; \
    apt-get install -y --no-install-recommends \
        ca-certificates chromium fonts-liberation fonts-noto-cjk \
        fonts-noto-color-emoji socat; \
    rm -rf /var/lib/apt/lists/*; \
    groupadd --gid 65532 croffle; \
    useradd --uid 65532 --gid 65532 --no-create-home \
        --home-dir /home/croffle --shell /usr/sbin/nologin croffle; \
    install -d -m 0755 /var/lib/croffle-node /var/lib/croffle-node/root; \
    install -d -o 65532 -g 65532 -m 0700 \
        /home/croffle /var/lib/croffle-node/state /var/lib/croffle-node/profiles

COPY --from=build /out/croffle-node /usr/local/bin/
COPY --from=agent-browser --chown=0:0 --chmod=0755 /agent-browser /usr/local/bin/agent-browser
COPY --chown=0:0 --chmod=0755 deploy/browser/entrypoint.sh /usr/local/bin/croffle-browser-entrypoint
COPY --chown=0:0 --chmod=0755 deploy/browser/chromium.sh /usr/local/bin/croffle-chromium
# No local files, downloads, or file dialogs, whoever drives the browser.
COPY --chown=0:0 --chmod=0644 deploy/browser/policy.json /etc/chromium/policies/managed/croffle.json

# Docker copies the owner and mode of state and profiles into a fresh named
# volume mounted there. The working directory `run` asks for is empty and
# read-only: this node offers no shell or file tools.
ENV HOME=/home/croffle \
    CROFFLE_NODE_STATE=/var/lib/croffle-node/state/node.state \
    CROFFLE_NODE_ROOT=/var/lib/croffle-node/root \
    CROFFLE_NODE_SCOPES=browser \
    CROFFLE_AGENT_BROWSER=/usr/local/bin/agent-browser \
    CROFFLE_BROWSER_PROFILES=/var/lib/croffle-node/profiles \
    AGENT_BROWSER_EXECUTABLE_PATH=/usr/local/bin/croffle-chromium

USER 65532:65532

# Fails the build if a binary does not start or is not the pinned version.
RUN set -eux; \
    croffle-node --version; \
    test "$(agent-browser --version)" = 'agent-browser 0.45.0'; \
    croffle-chromium --version

ENTRYPOINT ["/usr/local/bin/croffle-browser-entrypoint"]
CMD ["run"]
