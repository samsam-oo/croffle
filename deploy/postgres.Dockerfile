# syntax=docker/dockerfile:1

# PostgreSQL for deploy/compose.semantic.yaml: the official postgres:18-alpine image
# plus pgvector (PostgreSQL license), compiled here from the pinned release
# source, checked against the SHA-256 below. Built on the same image as
# before, so existing data volumes keep their binaries, C library, and
# collation behavior. Built by Compose:
#   docker compose --env-file .env -f deploy/compose.yaml \
#     -f deploy/compose.semantic.yaml build postgres
#
# The extension is enabled in the croffle database by entrypoint.sh on every
# start (see that file); the engine's role cannot create it.

FROM postgres:18-alpine

ADD --checksum=sha256:a9094dfb85ccdde3cbb295f1086d4c71a20db1d26bf1d6c39f07a7d164033eb4 \
    https://github.com/pgvector/pgvector/archive/refs/tags/v0.8.1.tar.gz /usr/src/pgvector.tar.gz

# OPTFLAGS='' builds for any CPU of the architecture instead of the build
# machine's (-march=native); with_llvm=no skips JIT bitcode, which would
# need the image's exact LLVM toolchain.
RUN set -eux; \
    apk add --no-cache --virtual .pgvector-build build-base; \
    mkdir /usr/src/pgvector; \
    tar -xzf /usr/src/pgvector.tar.gz -C /usr/src/pgvector --strip-components=1; \
    make -C /usr/src/pgvector OPTFLAGS='' with_llvm=no; \
    make -C /usr/src/pgvector install with_llvm=no; \
    apk del --no-network .pgvector-build; \
    rm -rf /usr/src/pgvector /usr/src/pgvector.tar.gz

COPY --chmod=0755 postgres/entrypoint.sh /usr/local/bin/croffle-entrypoint.sh
ENTRYPOINT ["croffle-entrypoint.sh"]
CMD ["postgres"]
