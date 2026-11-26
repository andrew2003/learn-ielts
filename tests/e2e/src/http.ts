import { randomUUID } from "node:crypto";
import { request } from "node:http";
import type { IncomingHttpHeaders } from "node:http";

import type { CookieJar } from "./cookies";

const WRITES = new Set(["POST", "PUT", "PATCH", "DELETE"]);

export interface SendOptions {
  jar?: CookieJar;
  headers?: Record<string, string>;
  body?: unknown;
  idempotencyKey?: string;
}

export interface Reply {
  status: number;
  headers: IncomingHttpHeaders;
  contentType: string;
  text: string;
  json: unknown;
}

export interface GatewayClient {
  send(method: string, path: string, options?: SendOptions): Promise<Reply>;
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

/**
 * A client on `node:http`, because `fetch` normalises `%2e%2e` and `..` out of a path and the
 * tests must send those bytes to the gateway as they are.
 */
export function createClient(baseUrl: string): GatewayClient {
  const base = new URL(baseUrl);
  return {
    send(method, path, options = {}) {
      const { jar, body } = options;
      const headers: Record<string, string> = {};
      const cookie = jar?.header();
      if (cookie !== undefined) {
        headers["Cookie"] = cookie;
      }
      if (WRITES.has(method)) {
        headers["X-Requested-With"] = "ielts-web";
        headers["Idempotency-Key"] = options.idempotencyKey ?? randomUUID();
        if (cookie !== undefined) {
          headers["Origin"] = base.origin;
        }
      }
      const payload = body === undefined ? undefined : JSON.stringify(body);
      if (payload !== undefined) {
        headers["Content-Type"] = "application/json";
        headers["Content-Length"] = String(Buffer.byteLength(payload));
      }
      Object.assign(headers, options.headers);

      return new Promise<Reply>((resolve, reject) => {
        const outgoing = request(
          { host: base.hostname, port: base.port, method, path, headers },
          (incoming) => {
            const chunks: Buffer[] = [];
            incoming.on("data", (chunk: Buffer) => chunks.push(chunk));
            incoming.on("error", reject);
            incoming.on("end", () => {
              const text = Buffer.concat(chunks).toString("utf8");
              const setCookies = incoming.headers["set-cookie"] ?? [];
              jar?.store(setCookies);
              resolve({
                status: incoming.statusCode ?? 0,
                headers: incoming.headers,
                contentType: incoming.headers["content-type"] ?? "",
                text,
                json: parseJson(text),
              });
            });
          },
        );
        outgoing.on("error", reject);
        outgoing.end(payload);
      });
    },
  };
}
