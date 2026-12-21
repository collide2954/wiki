// D164, D505: tests from end to end, against a real server and database.
// Each test carries the tag of the decision it checks (D498).
import { defineConfig, devices } from "@playwright/test";

const port = process.env.WIKI_E2E_PORT ?? "8090";

// A machine with no system libraries for the browsers can name a folder of
// them here. Only the browsers get it, not the server.
const libs = process.env.PW_BROWSER_LIBS;
const launchOptions = libs
  ? { env: { ...process.env, LD_LIBRARY_PATH: libs } as Record<string, string> }
  : {};

export default defineConfig({
  testDir: "e2e",
  forbidOnly: true,
  fullyParallel: true,
  use: { baseURL: `http://127.0.0.1:${port}`, launchOptions },
  webServer: {
    command: "cargo run -q -p wiki-server",
    cwd: "..",
    url: `http://127.0.0.1:${port}/health`,
    env: { WIKI_ADDR: `127.0.0.1:${port}`, RUST_LOG: "warn" },
    reuseExistingServer: false,
    timeout: 300_000,
  },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    { name: "firefox", use: { ...devices["Desktop Firefox"] } },
    { name: "webkit", use: { ...devices["Desktop Safari"] } },
  ],
});
