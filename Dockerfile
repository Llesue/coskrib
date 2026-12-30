# syntax=docker/dockerfile:1

# ---- Stage 1: build the embedded web frontend -------------------------------
FROM oven/bun:1 AS web-build
WORKDIR /src

# No lockfile is committed; install resolved versions from package.json.
COPY web/package.json ./web/package.json
RUN cd web && bun install

COPY VERSION ./VERSION
COPY web/ ./web/
RUN cd web && bun run build

# ---- Stage 2: build the single Rust binary (embeds web/dist) -----------------
FROM rust:1-bookworm AS rust-build
WORKDIR /src

COPY Cargo.toml Cargo.lock build.rs VERSION ./
COPY src ./src
COPY migrations ./migrations
COPY docs ./docs
COPY --from=web-build /src/web/dist ./web/dist

RUN cargo build --release --locked

# ---- Stage 3: minimal runtime ------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl sqlite3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /var/lib/writer --shell /usr/sbin/nologin writer \
    && install -d -o writer -g writer -m 0750 /var/lib/writer

COPY --from=rust-build /src/target/release/writer /usr/local/bin/writer
COPY scripts/backup.sh /usr/local/bin/writer-backup
COPY scripts/restore.sh /usr/local/bin/writer-restore
RUN chmod 0755 /usr/local/bin/writer /usr/local/bin/writer-backup /usr/local/bin/writer-restore

ENV BIND_ADDR=0.0.0.0:3000 \
    DATA_DIR=/var/lib/writer \
    RUST_LOG=writer=info

WORKDIR /var/lib/writer
VOLUME ["/var/lib/writer"]
EXPOSE 3000

USER writer
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD curl -fsS http://127.0.0.1:3000/api/health >/dev/null || exit 1

ENTRYPOINT ["/usr/local/bin/writer"]
