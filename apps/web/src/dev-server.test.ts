import { expect, test } from "vitest";

import config, { DEFAULT_GATEWAY_URL, resolveGatewayTarget } from "../vite.config";

test("dev_server_stays_on_loopback_contract_port", () => {
  expect(config.server).toMatchObject({ host: "127.0.0.1", port: 5173, strictPort: true });
});

test("t1_20_dev_proxy_is_loopback_only", () => {
  expect(DEFAULT_GATEWAY_URL).toBe("http://127.0.0.1:8080");
  expect(resolveGatewayTarget(undefined)).toBe("http://127.0.0.1:8080");
  expect(resolveGatewayTarget("http://127.0.0.1:8280")).toBe("http://127.0.0.1:8280");
  expect(resolveGatewayTarget("http://localhost:8280")).toBe("http://localhost:8280");
  expect(() => resolveGatewayTarget("http://evil.example:8080")).toThrow(/this machine/);
  expect(() => resolveGatewayTarget("http://10.0.0.5:8080")).toThrow(/this machine/);
  expect(config.server?.proxy).toHaveProperty("/api");
});
