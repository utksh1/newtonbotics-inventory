# syntax=docker/dockerfile:1.7
#
# NewtonBotics Inventory image: Rust API, built React SPA and local services.
# Build from the repository root:  docker build -t newtonbotics:latest .

# ---- 1. Web build (React / Vite) -------------------------------------------
FROM node:22-bookworm-slim AS web
WORKDIR /src
# e2e is an npm workspace, so its package.json must be present for the lockfile to resolve.
COPY package.json package-lock.json ./
COPY apps/web/package.json apps/web/package.json
COPY e2e/package.json e2e/package.json
RUN --mount=type=cache,target=/root/.npm \
    npm ci --workspace apps/web --include-workspace-root
COPY apps/web apps/web
RUN npm run build --workspace apps/web

# ---- 2. API build (Rust) ---------------------------------------------------
# Keep the Rust version in step with `edition = "2024"` in apps/api/Cargo.toml.
FROM rust:1.100-bookworm AS api
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY apps/api apps/api
# Migrations (apps/api/migrations) are embedded into the binary by sqlx::migrate!.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p newtonbotics-api --bins \
    && mkdir /out \
    && cp target/release/newtonbotics-api target/release/create_admin /out/ \
    && strip /out/newtonbotics-api /out/create_admin

# ---- 3. All-in-one runtime --------------------------------------------------
# The API, built SPA, PostgreSQL, Redis, and optional Caddy share one container.
FROM caddy:2-alpine AS caddy
FROM redis:7-bookworm AS redis7

FROM postgres:16 AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl libssl3t64 tini \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin newton \
    && useradd --system --no-create-home --shell /usr/sbin/nologin redis \
    && mkdir -p /data /var/lib/redis \
    && chown redis:redis /data /var/lib/redis

WORKDIR /app
COPY --from=api /out/newtonbotics-api /app/newtonbotics-api
COPY --from=api /out/create_admin /usr/local/bin/create_admin
COPY --from=web /src/apps/web/dist /app/apps/web/dist
COPY --from=caddy /usr/bin/caddy /usr/bin/caddy
COPY --from=redis7 /usr/local/bin/redis-server /usr/local/bin/redis-server
COPY --from=redis7 /usr/local/bin/redis-cli /usr/local/bin/redis-cli
COPY deploy/Caddyfile /etc/caddy/Caddyfile
COPY --chmod=755 docker/all-in-one-entrypoint.sh /usr/local/bin/all-in-one-entrypoint

ENV APP_ENV=production \
    PORT=3000 \
    STATIC_DIR=/app/apps/web/dist \
    PGDATA=/var/lib/postgresql/data
EXPOSE 3000 5432 6379 80 443 443/udp

HEALTHCHECK --interval=15s --timeout=5s --start-period=30s --retries=5 \
    CMD curl -fsS "http://127.0.0.1:${PORT}/api/health" >/dev/null || exit 1

STOPSIGNAL SIGTERM
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/all-in-one-entrypoint"]
