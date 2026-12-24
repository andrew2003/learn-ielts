import { afterEach, describe, expect, test, vi } from "vitest";

import "../../test/idb";
import { FakeGateway } from "../../test/fake-gateway";
import { makeTopic } from "../../test/fake-sync";
import { cardId } from "../../test/fake-vocabulary";
import {
  AUDIO_BYTES,
  USER,
  audioLink,
  clientFor,
  dueCard,
  fakeAudioFiles,
} from "../../test/offline-harness";
import { deleteDownload, downloadPack } from "./download";
import { read } from "./db";
import { offlineEnv, resetOfflineEnv } from "./env";
import { purgeAll, purgeDownloaded } from "./purge";
import { audioIndex, deleteEverything, readCards, readPack, readQueue, savedMe } from "./store";
import { syncNow } from "./sync";

afterEach(() => {
  resetOfflineEnv();
  vi.restoreAllMocks();
});

function server(count: number): FakeGateway {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.vocabulary.cards = Array.from({ length: count }, (_, index) =>
    dueCard(index + 1, { audio_uk_url: audioLink(index + 1) }),
  );
  gateway.sync.grammar = [makeTopic("GR-1-01")];
  return gateway;
}

test("f13_r11_download_bounds_and_etag", async () => {
  const gateway = server(3);
  const api = clientFor(gateway);
  fakeAudioFiles([audioLink(2)]);

  const first = await downloadPack(api, USER);
  expect(first).toMatchObject({ audioSkipped: 1, audioCapped: false });
  expect(Object.keys(await audioIndex(USER))).toHaveLength(2);
  // Signed links are never kept.
  expect(JSON.stringify(await readCards(USER))).not.toContain("sig=");

  // A file is missing, so the next download asks for the links again instead of a 304.
  fakeAudioFiles();
  await downloadPack(api, USER);
  expect(gateway.calls.at(-1)?.headers.get("If-None-Match")).toBeNull();
  expect(Object.keys(await audioIndex(USER))).toHaveLength(3);

  const stored = await readPack(USER);
  const asked = fakeAudioFiles();
  vi.spyOn(offlineEnv, "now").mockReturnValue(Date.parse("2027-01-02T00:00:00Z"));
  await downloadPack(api, USER);
  const call = gateway.calls.filter((item) => item.path === "/api/v1/sync/pack").at(-1);
  expect(call?.headers.get("If-None-Match")).toBe(stored?.etag);
  expect(asked).toEqual([]);
  expect(await readCards(USER)).toHaveLength(3);
  const after = await readPack(USER);
  expect(after?.grammar).toEqual(stored?.grammar);
  expect(after?.downloaded_at).toBe("2027-01-02T00:00:00.000Z");
});

test("f13_r11_audio_stops_at_the_cap", async () => {
  const gateway = server(5);
  offlineEnv.maxAudioBytes = AUDIO_BYTES * 2 + 1;
  fakeAudioFiles();
  const summary = await downloadPack(clientFor(gateway), USER);
  expect(summary.audioCapped).toBe(true);
  expect(Object.keys(await audioIndex(USER))).toHaveLength(2);
  expect(await readCards(USER)).toHaveLength(5);
});

test("f13_r02_deleting_the_download_keeps_the_queue", async () => {
  const gateway = server(2);
  const api = clientFor(gateway);
  fakeAudioFiles();
  await downloadPack(api, USER);
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  await api.createCard({ headword: "lantern" }, "key");
  await deleteDownload(USER);
  expect(await readCards(USER)).toEqual([]);
  expect(await readPack(USER)).toBeNull();
  expect(await audioIndex(USER)).toEqual({});
  expect(await readQueue(USER)).toHaveLength(1);
});

test("f13_r02_an_offline_edit_keeps_the_stored_audio", async () => {
  const gateway = server(1);
  const api = clientFor(gateway);
  fakeAudioFiles();
  await downloadPack(api, USER);
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);

  const before = await api.getCard(cardId(1));
  const edited = await api.updateCard(
    cardId(1),
    [{ field: "note", base_revision: 0, value: "seen" }],
    "key",
  );
  expect(before.audio_uk_url).not.toBeNull();
  expect(edited.card.audio_uk_url).toBe(before.audio_uk_url);
});

describe("f13_r06_work_in_flight_stores_nothing_after_a_purge", () => {
  const keysOf = (store: "pack" | "cards" | "audio" | "meta") =>
    read(async (tx) => (await tx.list(store, "")).map((row) => row.key));

  const expectNothingStored = async () => {
    expect(await keysOf("audio")).toEqual([]);
    expect(await keysOf("cards")).toEqual([]);
    expect(await keysOf("pack")).toEqual([]);
    expect((await keysOf("meta")).filter((key) => key !== `${USER}|persist`)).toEqual([]);
  };

  function deferred<T>() {
    let resolve: (value: T) => void = () => undefined;
    const promise = new Promise<T>((done) => {
      resolve = done;
    });
    return { promise, resolve };
  }

  /** Audio links that answer only when told to. */
  function heldFiles() {
    const waiting: (() => void)[] = [];
    offlineEnv.fetch = () =>
      new Promise((resolve) => {
        waiting.push(() => {
          resolve(new Response(new Uint8Array(AUDIO_BYTES)));
        });
      });
    return waiting;
  }

  test.each([
    ["signing out", () => purgeAll(USER)],
    ["a lost session", () => purgeDownloaded(USER)],
    ["deleting the download", () => deleteDownload(USER)],
    ["signing out in another tab", () => deleteEverything(USER)],
  ])("a download whose audio is loading, after %s", async (_name, purge) => {
    const files = heldFiles();
    const asked: number[] = [];
    const running = downloadPack(clientFor(server(5)), USER, (done) => asked.push(done));
    await vi.waitFor(() => {
      expect(files).toHaveLength(3);
    });

    await purge();
    for (const answer of files) {
      answer();
    }
    await running;

    await expectNothingStored();
    // The files that were not asked for yet are left alone.
    expect(files).toHaveLength(3);
  });

  test("audio that a round of sending is loading", async () => {
    const gateway = server(1);
    const api = clientFor(gateway);
    fakeAudioFiles();
    await downloadPack(api, USER);
    const files = heldFiles();
    gateway.vocabulary.cards.push(dueCard(2, { audio_uk_url: audioLink(2) }));
    gateway.sync.note(cardId(2));
    const running = syncNow(api, USER);
    await vi.waitFor(() => {
      expect(files).toHaveLength(1);
    });

    await purgeAll(USER);
    files[0]?.();
    await running;

    await expectNothingStored();
  });

  test("a download that still waits for the last send", async () => {
    const gateway = server(1);
    const api = clientFor(gateway);
    fakeAudioFiles();
    await downloadPack(api, USER);
    const packs = gateway.sync.packCalls;
    const slow = deferred<undefined>();
    const pull = vi.spyOn(api, "getSyncChanges").mockImplementation(async (since) => {
      await slow.promise;
      return { changes: [], next: since, has_more: false };
    });
    const running = downloadPack(api, USER);
    await vi.waitFor(() => {
      expect(pull).toHaveBeenCalled();
    });

    await purgeAll(USER);
    slow.resolve(undefined);
    await running;

    await expectNothingStored();
    // Whoever is signed in by now must not be asked for on behalf of this learner.
    expect(gateway.sync.packCalls).toBe(packs);
  });

  test("the question whether the browser keeps the data", async () => {
    const answer = deferred<boolean>();
    const persist = vi.fn(() => answer.promise);
    vi.stubGlobal("navigator", { onLine: true, storage: { persist } });
    try {
      fakeAudioFiles();
      const running = downloadPack(clientFor(server(1)), USER);
      await vi.waitFor(() => {
        expect(persist).toHaveBeenCalled();
      });
      await purgeAll(USER);
      answer.resolve(true);
      await running;
      expect(await keysOf("meta")).toEqual([]);
      await expectNothingStored();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  test("the answer to who is signed in", async () => {
    const gateway = server(1);
    const slow = deferred<undefined>();
    const remote = vi.fn(async (...args: Parameters<typeof gateway.fetch>) => {
      const response = await gateway.fetch(...args);
      await slow.promise;
      return response;
    });
    const running = clientFor({ fetch: remote }).getMe();
    await vi.waitFor(() => {
      expect(remote).toHaveBeenCalled();
    });

    await purgeAll(USER);
    slow.resolve(undefined);
    await running;
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(await savedMe()).toBeNull();
    await clientFor(gateway).getMe();
    await vi.waitFor(async () => {
      expect((await savedMe())?.id).toBe(USER);
    });
  });
});
