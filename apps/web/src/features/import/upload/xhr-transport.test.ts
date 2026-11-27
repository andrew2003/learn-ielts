import { expect, test } from "vitest";

import { ResumeStore, RESUME_KEY, RESUME_MAX_AGE_MS } from "./resume-store";
import { createXhrTransport } from "./xhr-transport";
import type { XhrLike } from "./xhr-transport";

class StubXhr implements XhrLike {
  upload: XhrLike["upload"] = { onprogress: null };
  onload: XhrLike["onload"] = null;
  onerror: XhrLike["onerror"] = null;
  onabort: XhrLike["onabort"] = null;
  status = 200;
  withCredentials = true;
  opened: string[] = [];
  sent: Blob[] = [];
  headers: Record<string, string> = { ETag: '"abc"' };
  aborted = false;
  open(method: string, url: string) {
    this.opened = [method, url];
  }
  send(body: Blob) {
    this.sent.push(body);
  }
  abort() {
    this.aborted = true;
    this.onabort?.(new ProgressEvent("abort"));
  }
  getResponseHeader(name: string) {
    return this.headers[name] ?? null;
  }
}

test("f01_r02_transport_puts_without_credentials_or_custom_headers", async () => {
  const stub = new StubXhr();
  const transport = createXhrTransport(() => stub);
  const progress: number[] = [];
  const pending = transport.putPart({
    url: "https://files.test/u/1/1",
    blob: new Blob(["abc"]),
    signal: new AbortController().signal,
    onProgress: (loaded) => {
      progress.push(loaded);
    },
  });
  stub.upload.onprogress?.(new ProgressEvent("progress", { loaded: 2 }));
  stub.onload?.(new ProgressEvent("load"));
  await expect(pending).resolves.toEqual({ etag: '"abc"' });
  expect(stub.withCredentials).toBe(false);
  expect(stub.opened).toEqual(["PUT", "https://files.test/u/1/1"]);
  expect("setRequestHeader" in stub).toBe(false);
  expect(progress).toEqual([2]);
});

test("f01_r02_transport_reports_missing_etag_errors_and_abort", async () => {
  const none = new StubXhr();
  none.headers = {};
  const noEtag = createXhrTransport(() => none).putPart({
    url: "u",
    blob: new Blob(["a"]),
    signal: new AbortController().signal,
    onProgress: () => undefined,
  });
  none.onload?.(new ProgressEvent("load"));
  await expect(noEtag).resolves.toEqual({ etag: null });

  const denied = new StubXhr();
  denied.status = 403;
  const rejected = createXhrTransport(() => denied).putPart({
    url: "u",
    blob: new Blob(["a"]),
    signal: new AbortController().signal,
    onProgress: () => undefined,
  });
  denied.onload?.(new ProgressEvent("load"));
  await expect(rejected).rejects.toMatchObject({ status: 403 });

  const broken = new StubXhr();
  const lost = createXhrTransport(() => broken).putPart({
    url: "u",
    blob: new Blob(["a"]),
    signal: new AbortController().signal,
    onProgress: () => undefined,
  });
  broken.onerror?.(new ProgressEvent("error"));
  await expect(lost).rejects.toMatchObject({ status: null });

  const stopped = new StubXhr();
  const control = new AbortController();
  const cut = createXhrTransport(() => stopped).putPart({
    url: "u",
    blob: new Blob(["a"]),
    signal: control.signal,
    onProgress: () => undefined,
  });
  control.abort();
  await expect(cut).rejects.toMatchObject({ name: "AbortError" });
  expect(stopped.aborted).toBe(true);
});

test("f01_r02_resume_store_keeps_etags_only_for_a_day", () => {
  localStorage.clear();
  let now = 1_000_000;
  const store = new ResumeStore(localStorage, () => now);
  store.save("sha", "up-1", new Map([[1, "e1"]]));
  expect(store.get("sha")).toEqual({ uploadId: "up-1", etags: new Map([[1, "e1"]]) });
  now += RESUME_MAX_AGE_MS + 1;
  expect(store.get("sha")).toBeNull();
  localStorage.setItem(RESUME_KEY, "not json");
  expect(store.get("sha")).toBeNull();
  store.save("sha2", "up-2", new Map());
  store.drop("sha2");
  expect(store.get("sha2")).toBeNull();
});
