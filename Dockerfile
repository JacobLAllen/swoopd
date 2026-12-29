# syntax=docker/dockerfile:1

# ---- 1. Build the React frontend -------------------------------------------
FROM node:22-alpine AS web
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# ---- 2. Build the Rust server ----------------------------------------------
FROM rust:1-bookworm AS server
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src
RUN cargo build --release --locked

# ---- 3. Runtime image ------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin swoopd

WORKDIR /app

COPY --from=server /app/target/release/swoopd /usr/local/bin/swoopd
COPY --from=web /app/web/dist /app/web/dist

ENV HOST=0.0.0.0 \
    PORT=3000 \
    DATA_DIR=/data \
    FRONTEND_DIR=/app/web/dist \
    RUST_LOG=swoopd=info,tower_http=info

RUN mkdir -p /data && chown -R swoopd:swoopd /data && chmod 700 /data

USER swoopd
VOLUME ["/data"]
EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:3000/api/healthcheck || exit 1

CMD ["swoopd"]
