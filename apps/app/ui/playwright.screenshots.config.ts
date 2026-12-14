import { defineConfig, devices } from "@playwright/test";

import { DEV_PORT as PORT } from "./devServer";

/**
 * Not tests: the README's screenshots of the app, against the fake
 * daemon. `tools/screenshots/capture.sh` runs this in Playwright's container.
 */
export default defineConfig({
  testDir: "screenshots",
  reporter: "list",
  use: { baseURL: `http://localhost:${PORT}` },
  // Captured with WebKit, the engine Snappy's window runs in on macOS.
  projects: [
    {
      name: "macos",
      testMatch: "app.spec.ts",
      use: { ...devices["Desktop Safari"] },
    },
    // Chromium encodes WebP, which WebKit can't, so the README's images are made here.
    {
      name: "readme",
      testMatch: "readme.spec.ts",
      use: { ...devices["Desktop Chrome"] },
      dependencies: ["macos"],
    },
  ],
  webServer: {
    command: `vite --port ${PORT} --strictPort`,
    port: PORT,
    reuseExistingServer: true,
  },
});
