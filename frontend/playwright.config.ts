import { defineConfig } from "@playwright/test";

/**
 * End-to-end walkthrough against a running demo stack (see docs/DEMO_SETUP.md):
 *   backend  STANDLY_MODE=demo STANDLY_DEMO_NOW=2026-12-18T10:30:00+05:30 uvicorn ... --port 8010
 *   frontend STANDLY_API_URL=http://localhost:8010 npm run build && npx next start -p 3010
 * Uses the locally installed Chrome (no browser download).
 * CAPTURE=1 writes screenshots to ../docs/assets/screenshots; VIDEO=1 records the run.
 */
export default defineConfig({
  testDir: "./e2e",
  timeout: 120_000,
  fullyParallel: false,
  workers: 1,
  reporter: [["list"]],
  use: {
    baseURL: process.env.STANDLY_WEB_URL ?? "http://localhost:3010",
    channel: "chrome",
    viewport: { width: 1440, height: 900 },
    video: process.env.VIDEO === "1" ? { mode: "on", size: { width: 1440, height: 900 } } : "off",
    launchOptions: { slowMo: process.env.VIDEO === "1" ? 250 : 0 },
  },
  outputDir: "../demo/output/playwright",
});
