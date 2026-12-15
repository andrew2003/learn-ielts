export const MAX_TAKES = 3;

export interface Take {
  id: number;
  url: string;
  durationMs: number;
}

/** Adds a take; the oldest ones beyond the limit are returned so their URLs can be released. */
export function addTake(takes: readonly Take[], take: Take): { kept: Take[]; dropped: Take[] } {
  const all = [...takes, take];
  return { kept: all.slice(-MAX_TAKES), dropped: all.slice(0, -MAX_TAKES) };
}
