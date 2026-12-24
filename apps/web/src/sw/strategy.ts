export type Strategy = "passthrough" | "navigate" | "asset";

/**
 * What the service worker does with a request. It only ever answers for the files of the app
 * itself: nothing of the API, of another origin, or that writes.
 */
export function strategyFor(
  request: { url: string; method: string; mode: string },
  origin: string,
  precached: readonly string[],
): Strategy {
  const url = new URL(request.url);
  const api = url.pathname === "/api" || url.pathname.startsWith("/api/");
  if (request.method !== "GET" || url.origin !== origin || api) {
    return "passthrough";
  }
  if (request.mode === "navigate") {
    return "navigate";
  }
  return precached.includes(url.pathname) ? "asset" : "passthrough";
}
