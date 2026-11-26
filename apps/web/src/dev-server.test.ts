import { expect, test } from "vitest";

import config from "../vite.config";

test("dev_server_stays_on_loopback_contract_port", () => {
  expect(config.server).toMatchObject({ host: "127.0.0.1", port: 5173, strictPort: true });
});
