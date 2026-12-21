# NewtonBotics Lab Inventory

The project is a React web app backed by a Rust API, PostgreSQL, and Redis.

## Local setup

1. Install Rust, Node.js, npm, and Docker Compose.
2. Copy `.env.example` to `.env` and set credentials when you add OAuth or email configuration.
3. Start local services with `docker compose up -d`.
4. Start the API with `cargo run -p newtonbotics-api`.
5. Start the web app in another terminal with `npm run dev --workspace apps/web`.

The Vite server runs at `http://localhost:5173` and proxies `/api` requests to the API at `http://localhost:3000`.

Run `cargo test --workspace`, `npm run typecheck`, and `npm run build` for the foundation checks.
