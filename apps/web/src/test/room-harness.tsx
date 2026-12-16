import { onlineManager } from "@tanstack/react-query";
import { cleanup, configure } from "@testing-library/react";
import { afterEach, vi } from "vitest";

import { audioEngineEnv } from "../features/room/audio/engine";
import { preloadEnv, sha256Hex } from "../features/room/audio/preload";
import { FakeAudioContext } from "./fake-web-audio";
import { DEFAULT_ME, FakeGateway } from "./fake-gateway";
import { ATTEMPT_ID, PART_MS, fillQuestions, mediaId } from "./fake-practice";
import type { AttemptRecord, FakeAudioPart, FakeGroup, FakeQuestion } from "./fake-practice";
import { renderApp } from "./render-app";

/** The room code is loaded on first use, which can take a while on a busy machine. */
configure({ asyncUtilTimeout: 5000 });
vi.setConfig({ testTimeout: 20_000 });

export const USER = DEFAULT_ME.id;
export const TOKEN = "lease-token-initial";

export function leaseKey(attemptId = ATTEMPT_ID): string {
  return `learn-ielts:lease:${USER}:${attemptId}`;
}

/** Bytes of one part: every part is different, so a mix-up is caught by the hash. */
export function partBytes(part: number): ArrayBuffer {
  const array = new Uint8Array(2048);
  for (let i = 0; i < array.length; i += 1) {
    array[i] = (i * 13 + part * 31) % 251;
  }
  return array.buffer;
}

/** Streams of the slow parts: `release(part)` lets the rest of the bytes through. */
export const slowStreams = new Map<number, ReadableStreamDefaultController<Uint8Array>>();

export function release(part: number): void {
  const controller = slowStreams.get(part);
  controller?.enqueue(new Uint8Array(partBytes(part).slice(1024)));
  controller?.close();
  slowStreams.delete(part);
}

export const contextHolder: { current: FakeAudioContext | null; all: FakeAudioContext[] } = {
  current: null,
  all: [],
};

const saved = {
  create: audioEngineEnv.createContext,
  fetch: preloadEnv.fetch,
  now: preloadEnv.now,
};

afterEach(() => {
  // Unmount first, so a download still running never reaches the real network.
  cleanup();
  audioEngineEnv.createContext = saved.create;
  preloadEnv.fetch = saved.fetch;
  preloadEnv.now = saved.now;
  contextHolder.current = null;
  contextHolder.all = [];
  slowStreams.clear();
});

export interface RoomOptions {
  state?: AttemptRecord["state"];
  remainingMs?: number;
  audioPosMs?: number;
  /** The tab holds this token; `null` means a tab that never claimed. */
  token?: string | null;
  questions?: FakeQuestion[];
  groups?: FakeGroup[];
  interruptLimit?: number;
  reviewMs?: number;
  /** Parts whose download never finishes. */
  slowParts?: number[];
  attemptId?: string;
  segments?: FakeAudioPart["segments"];
  gateway?: FakeGateway;
  fakeAudio?: boolean;
  /** Opens a practice attempt at `/practice/:id`. */
  practice?: {
    reveal?: "after_group" | "after_question" | "at_end";
    timerMs?: number;
    selection?: number[];
  };
}

export function openRoom(options: RoomOptions = {}) {
  const gateway = options.gateway ?? new FakeGateway({ signedIn: true });
  const audio: FakeAudioPart[] = [1, 2, 3, 4].map((part) => ({
    part,
    media_id: mediaId(part),
    duration_ms: PART_MS,
    sha256: sha256Hex(partBytes(part)),
  }));
  for (const part of audio) {
    gateway.practice.media.set(part.media_id, new Uint8Array(partBytes(part.part)));
  }
  const slow = new Set(options.slowParts ?? []);
  preloadEnv.fetch = (url) => {
    const id = /media\.test\/([^?]+)/.exec(url)?.[1] ?? "";
    const part = audio.find((p) => p.media_id === id)?.part ?? 0;
    if (slow.has(part)) {
      const half = partBytes(part).slice(0, 1024);
      const stream = new ReadableStream<Uint8Array>({
        start(controller) {
          controller.enqueue(new Uint8Array(half));
          slowStreams.set(part, controller);
        },
      });
      return Promise.resolve(new Response(stream, { headers: { "Content-Length": String(2048) } }));
    }
    return Promise.resolve(new Response(partBytes(part)));
  };
  audioEngineEnv.createContext = () => {
    const context = new FakeAudioContext();
    context.secondsOf = (bytes) => bytes / 100;
    contextHolder.current = context;
    contextHolder.all.push(context);
    return context;
  };
  const id = options.attemptId ?? ATTEMPT_ID;
  const existing = gateway.practice.attempts.get(id);
  const record =
    existing ??
    gateway.practice.seed({
      id,
      owner: USER,
      state: options.state ?? (options.practice === undefined ? "listening" : "practicing"),
      ...(options.practice === undefined ? {} : { practice: options.practice }),
      ...(options.remainingMs === undefined ? {} : { remainingMs: options.remainingMs }),
      ...(options.audioPosMs === undefined ? {} : { audioPosMs: options.audioPosMs }),
      ...(options.reviewMs === undefined ? {} : { reviewMs: options.reviewMs }),
      ...(options.questions === undefined ? {} : { questions: options.questions }),
      ...(options.groups === undefined ? {} : { groups: options.groups }),
      ...(options.interruptLimit === undefined ? {} : { interruptLimit: options.interruptLimit }),
      audio,
      token: TOKEN,
    });
  if (options.token !== null) {
    sessionStorage.setItem(leaseKey(id), options.token ?? existing?.token ?? TOKEN);
  }
  const view = renderApp({
    gateway,
    path: `${options.practice === undefined ? "/exam" : "/practice"}/${id}`,
  });
  return { ...view, gateway, record };
}

export { ATTEMPT_ID, fillQuestions };

/** Makes the tab look hidden, which flushes the answers at once. */
export function setVisibility(state: "hidden" | "visible"): void {
  Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
}

afterEach(() => {
  Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
  onlineManager.setOnline(true);
});

export async function until(check: () => boolean, ms = 4000): Promise<void> {
  const end = Date.now() + ms;
  while (!check() && Date.now() < end) {
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}
