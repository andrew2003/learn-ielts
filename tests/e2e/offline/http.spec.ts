import { createServer } from "node:http";
import type { IncomingHttpHeaders, Server } from "node:http";
import type { AddressInfo } from "node:net";

import { expect, test } from "@playwright/test";

import { CookieJar } from "../src/cookies";
import { createClient } from "../src/http";

interface Seen {
  method: string | undefined;
  target: string | undefined;
  headers: IncomingHttpHeaders;
}

async function withServer(
  respond: (seen: Seen) => {
    status: number;
    headers?: Record<string, string | string[]>;
    body?: string;
  },
  run: (baseUrl: string, seen: Seen[]) => Promise<void>,
): Promise<void> {
  const seen: Seen[] = [];
  const server: Server = createServer((request, response) => {
    const entry = { method: request.method, target: request.url, headers: request.headers };
    seen.push(entry);
    const answer = respond(entry);
    response.writeHead(answer.status, answer.headers);
    response.end(answer.body ?? "");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  try {
    await run(`http://127.0.0.1:${String(port)}`, seen);
  } finally {
    await new Promise<void>((resolve) =>
      server.close(() => {
        resolve();
      }),
    );
  }
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

test("f10_r03_http_client_sends_csrf_origin_and_a_fresh_key_on_writes", async () => {
  await withServer(
    () => ({ status: 204 }),
    async (baseUrl, seen) => {
      const client = createClient(baseUrl);
      const jar = new CookieJar();
      jar.store(["ielts_at=token; Max-Age=600"]);
      await client.send("DELETE", "/api/v1/me/devices/1", { jar });
      await client.send("POST", "/api/v1/auth/otp", { body: { email: "a@example.test" } });
      await client.send("POST", "/api/v1/auth/otp", { body: { email: "a@example.test" } });
      await client.send("GET", "/api/v1/me", { jar });

      const [withCookie, anonymous, anonymousAgain, read] = seen.map((entry) => entry.headers);
      expect(withCookie?.["x-requested-with"]).toBe("ielts-web");
      expect(withCookie?.["origin"]).toBe(baseUrl);
      expect(withCookie?.["cookie"]).toBe("ielts_at=token");
      expect(anonymous?.["x-requested-with"]).toBe("ielts-web");
      expect(anonymous?.["origin"]).toBeUndefined();
      expect(anonymous?.["content-type"]).toBe("application/json");
      expect(String(withCookie?.["idempotency-key"])).toMatch(UUID);
      expect(String(anonymous?.["idempotency-key"])).toMatch(UUID);
      expect(anonymous?.["idempotency-key"]).not.toBe(anonymousAgain?.["idempotency-key"]);
      expect(read?.["x-requested-with"]).toBeUndefined();
      expect(read?.["idempotency-key"]).toBeUndefined();
      expect(read?.["origin"]).toBeUndefined();
    },
  );
});

test("f10_r03_http_client_keeps_headers_given_by_the_caller_and_reads_the_answer", async () => {
  await withServer(
    () => ({
      status: 404,
      headers: {
        "content-type": "application/problem+json",
        "set-cookie": ["ielts_at=new; Max-Age=600", "ielts_rt=r; Max-Age=600"],
      },
      body: JSON.stringify({ code: "NOT_FOUND" }),
    }),
    async (baseUrl, seen) => {
      const jar = new CookieJar();
      const reply = await createClient(baseUrl).send("PATCH", "/api/v1/me", {
        jar,
        idempotencyKey: "fixed-key",
        headers: { "X-User-Id": "someone" },
        body: { display_name: "x" },
      });
      expect(seen[0]?.headers["idempotency-key"]).toBe("fixed-key");
      expect(seen[0]?.headers["x-user-id"]).toBe("someone");
      expect(reply.status).toBe(404);
      expect(reply.contentType).toBe("application/problem+json");
      expect(reply.json).toEqual({ code: "NOT_FOUND" });
      expect(jar.header()).toBe("ielts_at=new; ielts_rt=r");
    },
  );
});

test("f10_r03_raw_paths_are_not_normalised_by_the_client", async () => {
  await withServer(
    () => ({ status: 404 }),
    async (baseUrl, seen) => {
      const client = createClient(baseUrl);
      const paths = [
        "/api/v1/%2e%2e/internal/v1/jwks",
        "/api/v1/../internal/v1/jwks",
        "/api/v1//me",
      ];
      for (const path of paths) {
        await client.send("GET", path);
      }
      expect(seen.map((entry) => entry.target)).toEqual(paths);
    },
  );
});
