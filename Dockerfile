# TFS Rust game server.
#
# Build stage: compiles the release binary. LuaJIT is vendored by mlua, and SQLx checks
# queries against the committed `.sqlx/` cache, so no database is needed.
# No BuildKit cache mounts: Compose on some hosts still uses the legacy builder.

# Keep in step with `rust-toolchain.toml` (not copied in, so rustup fetches nothing extra).
FROM rust:1.100.1-bookworm AS builder

RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential pkg-config \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY rust-src ./rust-src
COPY crates ./crates
COPY tools ./tools
COPY .sqlx ./.sqlx

ENV SQLX_OFFLINE=true \
    CARGO_TERM_COLOR=never

RUN cargo build --release --locked --bin tfs-rust

# Runtime stage: the binary, the data pack and the migrations, run as an unprivileged user.
FROM debian:bookworm-slim AS runtime

LABEL org.opencontainers.image.title="tfs-rust" \
      org.opencontainers.image.description="Tibia 7.72 game server written in Rust" \
      org.opencontainers.image.source="https://github.com/Tezoze/TFS-RUST" \
      org.opencontainers.image.licenses="GPL-2.0-only"

# mariadb-client: the server copies its database with mariadb-dump.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libgcc-s1 bash mariadb-client \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 1000 --home-dir /srv --create-home tfs

COPY --from=builder /src/target/release/tfs-rust /usr/local/bin/tfs-rust
COPY --chown=tfs:tfs config.lua.dist /srv/config.lua
COPY --chown=tfs:tfs key.pem /srv/key.pem
COPY --chown=tfs:tfs data /srv/data
COPY --chown=tfs:tfs crates/tfs-rust-db/migrations /srv/migrations
COPY docker/entrypoint.sh /usr/local/bin/tfs-rust-entrypoint.sh

# Strip CR so `docker compose up --build` still runs when the Windows
# checkout of entrypoint.sh is CRLF.
RUN sed -i 's/\r$//' /usr/local/bin/tfs-rust-entrypoint.sh \
    && chmod +x /usr/local/bin/tfs-rust-entrypoint.sh \
    && mkdir -p /srv/data/logs /srv/state \
    && chown -R tfs:tfs /srv

ENV TFS_CONFIG=/srv/config.lua \
    TFS_DATA_DIR=/srv/data \
    TFS_RSA_PEM=/srv/key.pem \
    TFS_MIGRATIONS_DIR=/srv/migrations \
    TFS_LIVE_MAP_DIR=/srv/state \
    TFS_BACKUP_DIR=/srv/state/backups

# The live map file (`persistMapItems`) and the copies of the database are written here; mount
# a volume to keep them.
VOLUME /srv/state

WORKDIR /srv
USER tfs
EXPOSE 7171 7172
HEALTHCHECK --interval=30s --timeout=5s --start-period=120s --retries=3 \
    CMD bash -c 'echo > /dev/tcp/127.0.0.1/7171' || exit 1
# `docker stop` sends this signal. SIGINT saves and exits at once; the default SIGTERM
# starts the 7.72 six-minute close (`main.cc:90-94`), which Docker would kill long
# before anything is saved.
STOPSIGNAL SIGINT
ENTRYPOINT ["/usr/local/bin/tfs-rust-entrypoint.sh"]
