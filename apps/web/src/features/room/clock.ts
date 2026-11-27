/** What the last server reply said, and when it arrived on the monotonic clock of this page. */
export interface ClockBase {
  remainingMs: number;
  at: number;
}

export const nowMonotonic = (): number => performance.now();

export function baseFrom(remainingMs: number): ClockBase {
  return { remainingMs, at: nowMonotonic() };
}

/** Remaining time from the server's figure; the device's own calendar clock is never read. */
export function remainingOf(base: ClockBase, now: number = nowMonotonic()): number {
  return Math.max(Math.round(base.remainingMs - (now - base.at)), 0);
}

export function formatClock(ms: number): string {
  const total = Math.max(Math.ceil(ms / 1000), 0);
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const two = (n: number) => String(n).padStart(2, "0");
  return hours > 0
    ? `${String(hours)}:${two(minutes)}:${two(seconds)}`
    : `${two(minutes)}:${two(seconds)}`;
}

/** Marks at which the clock is announced, in seconds left. */
export const ANNOUNCE_AT_S = [600, 300, 60, 30] as const;

/** The marks that were crossed between two readings, highest first. */
export function crossedMarks(previousMs: number, currentMs: number): number[] {
  return ANNOUNCE_AT_S.filter((mark) => previousMs > mark * 1000 && currentMs <= mark * 1000);
}
