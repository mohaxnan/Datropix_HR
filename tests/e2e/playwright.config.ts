import { defineConfig, devices } from '@playwright/test';
import { MOCK_BASE_URL, MOCK_PORT } from './fixtures/mockMode';

// E2E suite for the web app (T-0016, Phase 1 gate G4). It starts the web dev server itself; the API is
// NOT needed (the shell shows its "unavailable" badge, which these tests do not depend on). The sign-in
// check `GET /v1/auth/session` is answered by a synthetic signed-in session in fixtures/session.ts.
// Port 5199 is fixed and strict so a dev server already running on Vite's default port is never reused.
const PORT = 5199;
const BASE_URL = `http://127.0.0.1:${PORT}`;

export default defineConfig({
  testDir: './specs',
  outputDir: './test-results',
  fullyParallel: true,
  // A flaky E2E test is a bug, never retried silently (knowledge/testing-conventions.md §11).
  retries: 0,
  forbidOnly: !!process.env.CI,
  reporter: [['list'], ['html', { open: 'never', outputFolder: './playwright-report' }]],
  use: {
    baseURL: BASE_URL,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
  webServer: [
    {
      // Run from the repo root so the npm workspace scripts (design tokens first) work as documented in web/README.md.
      command: `npm --prefix ../.. run dev -w @datropix/web -- --host 127.0.0.1 --port ${PORT} --strictPort`,
      url: BASE_URL,
      reuseExistingServer: false,
      timeout: 120_000,
    },
    {
      // T-0141: the same app in mock mode (MSW data in the page, no API) for screens that need data
      // (specs/narrow-screens.spec.ts). Own fixed port; tests opt in with `test.use({ baseURL: MOCK_BASE_URL })`.
      command: `npm --prefix ../.. run dev -w @datropix/web -- --mode mock --host 127.0.0.1 --port ${MOCK_PORT} --strictPort`,
      url: MOCK_BASE_URL,
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
});
