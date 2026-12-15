import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test } from "vitest";

import "../../../test/idb";

import type { SectionTranscript } from "../../../api/learning";
import { createApiClient } from "../../../api/client";
import { ApiProvider } from "../../../api/context";
import { FakeGateway } from "../../../test/fake-gateway";
import { SECTION_ID, sentenceId } from "../../../test/fake-learning";
import {
  nextRefreshDelay,
  transcriptProblem,
  useSectionTranscript,
} from "./use-section-transcript";

function setup() {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.learning.transcript = {
    section_id: SECTION_ID,
    audio: [
      {
        part: 1,
        url: "https://media.test/p1.mp3?sig=x",
        expires_at: "2026-12-14T09:30:00Z",
        duration_ms: 480_000,
      },
    ],
    sentences: [
      {
        id: sentenceId(1),
        part: 1,
        index: 0,
        text: "The library opens at nine on weekdays.",
        speaker: null,
        start_ms: 12_400,
        end_ms: 15_100,
        question_numbers: [3],
      },
    ],
  };
  const api = createApiClient({
    fetch: gateway.fetch,
    baseUrl: "http://gateway.test",
    appVersion: "test",
    onSessionLost: () => undefined,
  });
  const client = new QueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>
      <ApiProvider api={api}>{children}</ApiProvider>
    </QueryClientProvider>
  );
  return { gateway, wrapper };
}

test("f03_r02_transcript_is_never_stored_on_the_device", async () => {
  localStorage.clear();
  sessionStorage.clear();
  const { wrapper } = setup();
  const { result } = renderHook(() => useSectionTranscript(SECTION_ID), { wrapper });
  await waitFor(() => {
    expect(result.current.isSuccess).toBe(true);
  });
  const stored =
    JSON.stringify(Object.entries(localStorage)) + JSON.stringify(Object.entries(sessionStorage));
  expect(stored).not.toContain("library");
  expect(stored).not.toContain("media.test");
  const databases = await indexedDB.databases();
  for (const database of databases) {
    expect(database.name ?? "").not.toMatch(/transcript/i);
  }
});

test("f03_r02_transcript_refetches_before_the_links_expire_and_errors_are_typed", async () => {
  const { wrapper, gateway } = setup();
  const { result } = renderHook(() => useSectionTranscript(SECTION_ID), { wrapper });
  await waitFor(() => {
    expect(result.current.isSuccess).toBe(true);
  });
  const data = result.current.data;
  expect(data).toBeDefined();
  const expires = Date.parse("2026-12-14T09:30:00Z");
  expect(nextRefreshDelay(data as SectionTranscript, expires - 61_000)).toBe(1000);
  expect(nextRefreshDelay(data as SectionTranscript, expires)).toBe(0);
  gateway.learning.transcriptFailure = { status: 404, code: "NO_TRANSCRIPT" };
  await result.current.refetch();
  await waitFor(() => {
    expect(transcriptProblem(result.current.error)).toBe("NO_TRANSCRIPT");
  });
  gateway.learning.transcriptFailure = { status: 409, code: "EXAM_IN_PROGRESS" };
  await result.current.refetch();
  await waitFor(() => {
    expect(transcriptProblem(result.current.error)).toBe("EXAM_IN_PROGRESS");
  });
});
