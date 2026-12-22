import { useSyncExternalStore } from "react";

// Only says which bar to show. What is current always comes from the server.
const runKey = (userId: string) => `learn-ielts.daily-run.${userId}`;
const guidedKey = (userId: string) => `learn-ielts.guided-open.${userId}`;

/** Holds the values when the browser refuses storage. */
const memory = new Map<string, string>();
const listeners = new Set<() => void>();

function read(key: string): string | null {
  const held = memory.get(key);
  if (held !== undefined) {
    return held;
  }
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string | null): void {
  memory.delete(key);
  try {
    if (value === null) {
      localStorage.removeItem(key);
    } else {
      localStorage.setItem(key, value);
    }
  } catch {
    if (value !== null) {
      memory.set(key, value);
    }
  }
  for (const listener of listeners) {
    listener();
  }
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  window.addEventListener("storage", listener);
  return () => {
    listeners.delete(listener);
    window.removeEventListener("storage", listener);
  };
}

export const readRun = (userId: string): string | null => read(runKey(userId));
export const writeRun = (userId: string, date: string): void => {
  write(runKey(userId), date);
};
export const clearRun = (userId: string): void => {
  write(runKey(userId), null);
};
export const writeGuided = (userId: string, sessionId: string): void => {
  write(guidedKey(userId), sessionId);
};
export const clearGuided = (userId: string): void => {
  write(guidedKey(userId), null);
};

export function useRun(userId: string | null): string | null {
  return useSyncExternalStore(subscribe, () => (userId === null ? null : readRun(userId)));
}

export function useOpenGuided(userId: string | null): string | null {
  return useSyncExternalStore(subscribe, () => (userId === null ? null : read(guidedKey(userId))));
}
