import { vi } from "vitest";

import { createApiClient } from "../api/client";
import type { ApiClient } from "../api/client";
import { offlineEnv } from "../features/offline/env";
import { withOffline } from "../features/offline/api";
import { downloadPack } from "../features/offline/download";
import { DEFAULT_ME, FakeGateway } from "./fake-gateway";
import { makeCard } from "./fake-vocabulary";
import type { FakeCard } from "./fake-vocabulary";

export const USER = DEFAULT_ME.id;

export function clientFor(gateway: Pick<FakeGateway, "fetch">, userId: string = USER): ApiClient {
  const remote = createApiClient({
    fetch: gateway.fetch,
    baseUrl: "http://gateway.test",
    appVersion: "0.1.0-test",
    onSessionLost: () => undefined,
  });
  return withOffline(remote, () => userId);
}

export const AUDIO_BYTES = 1000;

/** Signed links answer with bytes; `failing` links answer 500. */
export function fakeAudioFiles(failing: readonly string[] = []): string[] {
  const asked: string[] = [];
  offlineEnv.fetch = (url) => {
    asked.push(url);
    return Promise.resolve(
      failing.includes(url)
        ? new Response(null, { status: 500 })
        : new Response(new Uint8Array(AUDIO_BYTES), {
            headers: { "Content-Type": "audio/mpeg" },
          }),
    );
  };
  return asked;
}

export const audioLink = (n: number) =>
  `https://media.example.test/card${String(n)}.mp3?sig=secret`;

/** A card with one memory that is long due. */
export function dueCard(n: number, overrides: Partial<FakeCard> = {}): FakeCard {
  return makeCard(n, {
    memories: [
      { memory: "read", enabled: true, due_at: "2020-01-01T00:00:00Z", reps: 1, lapses: 0 },
    ],
    ...overrides,
  });
}

export async function downloaded(gateway: FakeGateway, userId: string = USER): Promise<ApiClient> {
  const api = clientFor(gateway, userId);
  await api.getMe();
  await downloadPack(api, userId);
  return api;
}

export function goOffline(gateway: FakeGateway): void {
  gateway.offline = true;
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  window.dispatchEvent(new Event("offline"));
}

export function goOnline(gateway: FakeGateway): void {
  gateway.offline = false;
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
  window.dispatchEvent(new Event("online"));
}
