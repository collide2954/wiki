// D164: unit tests, with the coverage floor of D8.
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["src/**/*.test.ts"],
    coverage: {
      provider: "v8",
      include: ["src/**/*.ts"],
      // main.ts, view.ts and titles-main.ts join the modules to the page and to CodeMirror.
      // They need a browser, and the browser tests cover them.
      exclude: ["src/**/*.test.ts", "src/main.ts", "src/view.ts", "src/titles-main.ts"],
      thresholds: { lines: 95, functions: 95, branches: 95, statements: 95 },
    },
  },
});
