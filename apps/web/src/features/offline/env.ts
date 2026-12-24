export const offlineEnv = {
  /** For signed audio links, which are not part of the gateway. */
  fetch: (url: string): Promise<Response> => globalThis.fetch(url),
  now: (): number => Date.now(),
  maxAudioBytes: 300 * 1024 * 1024,
};

const defaults = { ...offlineEnv };

/** Tests call this between cases. */
export function resetOfflineEnv(): void {
  Object.assign(offlineEnv, defaults);
}
