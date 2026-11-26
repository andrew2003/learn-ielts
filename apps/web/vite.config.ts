import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export const DEV_SERVER = { host: "127.0.0.1", port: 5173, strictPort: true } as const;

export default defineConfig({
  plugins: [react()],
  server: DEV_SERVER,
  test: {
    environment: "happy-dom",
    setupFiles: ["./vitest.setup.ts"],
  },
});
