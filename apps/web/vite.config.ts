import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

import { serviceWorker } from "./src/sw/plugin.ts";

export const DEV_SERVER = { host: "127.0.0.1", port: 5173, strictPort: true } as const;
export const DEFAULT_GATEWAY_URL = "http://127.0.0.1:8080";

const LOOPBACK_HOSTS = new Set(["127.0.0.1", "localhost", "[::1]"]);

/** The dev proxy only ever forwards to a gateway on this machine. */
export function resolveGatewayTarget(value: string | undefined): string {
  const target = value === undefined || value === "" ? DEFAULT_GATEWAY_URL : value;
  const host = new URL(target).hostname;
  if (!LOOPBACK_HOSTS.has(host)) {
    throw new Error(
      `GATEWAY_URL must point to this machine (127.0.0.1 or localhost), got ${host}.`,
    );
  }
  return target;
}

export default defineConfig({
  plugins: [react(), serviceWorker()],
  server: {
    ...DEV_SERVER,
    proxy: { "/api": { target: resolveGatewayTarget(process.env["GATEWAY_URL"]) } },
  },
  test: {
    environment: "happy-dom",
    setupFiles: ["./vitest.setup.ts"],
  },
});
