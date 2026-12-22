# syntax=docker/dockerfile:1.7
#
# Production image for NewtonBotics Inventory: the Rust API plus the built React SPA.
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

# ---- 3. Runtime ------------------------------------------------------------
# Same Debian release as the builder image so the glibc versions match.
FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    # libssl3: the binary links OpenSSL dynamically (reqwest's default native-tls backend),
    # so install it explicitly instead of relying on it arriving through ca-certificates.
    && apt-get install -y --no-install-recommends ca-certificates curl libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin newton

WORKDIR /app
COPY --from=api /out/newtonbotics-api /app/newtonbotics-api
# create_admin is on PATH so `docker compose run --rm api create_admin` works.
COPY --from=api /out/create_admin /usr/local/bin/create_admin
COPY --from=web /src/apps/web/dist /app/apps/web/dist

ENV APP_ENV=production \
    PORT=3000 \
    STATIC_DIR=/app/apps/web/dist
USER newton
EXPOSE 3000

HEALTHCHECK --interval=15s --timeout=5s --start-period=30s --retries=5 \
    CMD curl -fsS "http://127.0.0.1:${PORT}/api/health" >/dev/null || exit 1

CMD ["/app/newtonbotics-api"]
