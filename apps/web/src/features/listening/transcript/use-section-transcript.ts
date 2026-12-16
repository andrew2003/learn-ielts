import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";

import type { ApiClient } from "../../../api/client";
import { useApi } from "../../../api/context";
import { ApiError } from "../../../api/errors";
import type { SectionTranscript } from "../../../api/learning";

export type TranscriptProblem = "NO_TRANSCRIPT" | "EXAM_IN_PROGRESS" | "NOT_FOUND" | "OTHER";

export function transcriptProblem(error: unknown): TranscriptProblem {
  if (error instanceof ApiError) {
    if (error.code === "NO_TRANSCRIPT" || error.code === "EXAM_IN_PROGRESS") {
      return error.code;
    }
    if (error.status === 404) {
      return "NOT_FOUND";
    }
  }
  return "OTHER";
}

const REFRESH_BEFORE_MS = 60_000;
const MAX_TIMER_MS = 2_147_483_647;

export function nextRefreshDelay(transcript: SectionTranscript, now: number): number | null {
  const times = transcript.audio.map((link) => Date.parse(link.expires_at)).filter(Number.isFinite);
  if (times.length === 0) {
    return null;
  }
  return Math.max(0, Math.min(...times) - REFRESH_BEFORE_MS - now);
}

/** The transcript lives in memory only: the answer is private and never stored on the device. */
export function transcriptQuery(api: ApiClient, sectionId: string) {
  return {
    queryKey: ["section-transcript", sectionId],
    queryFn: () => api.getSectionTranscript(sectionId),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
    refetchOnWindowFocus: false,
    retry: false,
  } as const;
}

export function useSectionTranscript(sectionId: string) {
  const api = useApi();
  const query = useQuery(transcriptQuery(api, sectionId));
  const { data, refetch } = query;
  useEffect(() => {
    if (data === undefined) {
      return undefined;
    }
    const delay = nextRefreshDelay(data, Date.now());
    if (delay === null) {
      return undefined;
    }
    const timer = setTimeout(
      () => {
        void refetch();
      },
      Math.min(delay, MAX_TIMER_MS),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [data, refetch]);
  return query;
}
