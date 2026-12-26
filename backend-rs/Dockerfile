# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS builder
WORKDIR /build
COPY backend-rs/Cargo.toml backend-rs/Cargo.lock* ./
COPY backend-rs/crates ./crates
COPY backend-rs/migrations ./migrations
COPY backend-rs/src ./src
RUN cargo build --release --bin standly-api --locked 2>/dev/null || cargo build --release --bin standly-api

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 1001 --create-home standly

WORKDIR /app
COPY --from=builder /build/target/release/standly-api /usr/local/bin/standly-api
COPY --from=builder /build/migrations /app/migrations
COPY seeds /app/seeds
RUN mkdir -p /app/data && chown -R standly:standly /app

USER standly
ENV STANDLY_BIND_ADDR=0.0.0.0:8000 \
    STANDLY_DB_PATH=/app/data/standly.db \
    STANDLY_SEEDS_DIR=/app/seeds \
    RUST_LOG=info,standly_api=info

EXPOSE 8000
HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8000/api/health || exit 1

ENTRYPOINT ["/usr/local/bin/standly-api"]
