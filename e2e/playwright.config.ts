import { defineConfig, devices } from '@playwright/test'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const baseURL = process.env.E2E_BASE_URL ?? 'http://localhost:3110'

export default defineConfig({
  testDir: '.',
  testMatch: /.*\.spec\.ts/,
  fullyParallel: false,
  workers: 2,
  timeout: 30_000,
  expect: { timeout: 8_000 },
  reporter: 'list',
  outputDir: 'test-results',
  use: {
    baseURL,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
    ...devices['Desktop Chrome'],
  },
  webServer: {
    command: 'npm run build --workspace apps/web && cargo run --manifest-path apps/api/Cargo.toml --bin newtonbotics-api',
    cwd: root,
    url: `${baseURL}/api/health`,
    timeout: 180_000,
    // A previously running server can keep an older index.html while Vite has
    // replaced its content-hashed route chunks. Always test against this build.
    reuseExistingServer: false,
    env: {
      ...process.env,
      DATABASE_URL: process.env.E2E_DATABASE_URL ?? 'postgres://newton:newton@127.0.0.1:5432/newtonbotics',
      REDIS_URL: process.env.E2E_REDIS_URL ?? 'redis://127.0.0.1:6379',
      APP_BASE_URL: baseURL,
      APP_ENV: 'development',
      PORT: new URL(baseURL).port || '3110',
      SMTP_USER: '',
      SMTP_PASS: '',
    },
  },
})
