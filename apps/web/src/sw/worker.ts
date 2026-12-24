import { strategyFor } from "./strategy";

interface Waiting extends Event {
  waitUntil: (work: Promise<unknown>) => void;
}

interface Fetching extends Event {
  request: Request;
  respondWith: (response: Promise<Response>) => void;
}

interface Scope {
  /** Written by the build in front of this script. */
  SHELL: { cache: string; prefix: string; files: string[] };
  location: { origin: string };
  addEventListener: ((type: "install" | "activate", on: (event: Waiting) => void) => void) &
    ((type: "fetch", on: (event: Fetching) => void) => void);
}

const scope = globalThis as unknown as Scope;
const { cache, prefix, files } = scope.SHELL;

const stored = (request: Request | string): Promise<Response | undefined> =>
  caches.match(request, { cacheName: cache, ignoreVary: true });

scope.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(cache)
      .then((held) => held.addAll(files.map((file) => new Request(file, { cache: "reload" })))),
  );
});

// A new version waits until every tab of the old one is closed, then drops the old files.
scope.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((names) =>
        Promise.all(
          names
            .filter((name) => name.startsWith(prefix) && name !== cache)
            .map((name) => caches.delete(name)),
        ),
      ),
  );
});

scope.addEventListener("fetch", (event) => {
  const { request } = event;
  const strategy = strategyFor(request, scope.location.origin, files);
  if (strategy === "navigate") {
    event.respondWith(
      fetch(request).catch(async () => (await stored("/index.html")) ?? Response.error()),
    );
  } else if (strategy === "asset") {
    event.respondWith(stored(request).then((response) => response ?? fetch(request)));
  }
});
