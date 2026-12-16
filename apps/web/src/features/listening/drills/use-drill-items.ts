import { useQueries } from "@tanstack/react-query";
import { useState } from "react";

import { useApi } from "../../../api/context";
import type { SectionTranscript } from "../../../api/learning";
import { useListeningSections } from "../page/use-listening-sections";
import type { ListeningSection } from "../page/use-listening-sections";
import type { PartLink } from "../player/segment-player";
import {
  nextRefreshDelay,
  transcriptProblem,
  transcriptQuery,
} from "../transcript/use-section-transcript";
import { buildSession, EXTRACTORS } from "./extract";
import type { DrillItem, DrillKind } from "./extract";

const MAX_PLAYABLE = 3;
const MAX_ASKED = 9;
const AT_ONCE = 2;
const MIN_REFRESH_MS = 1000;
// A longer timer overflows and fires at once.
const MAX_TIMER_MS = 2_147_483_647;

export type DrillState = "loading" | "ready" | "empty" | "error" | "exam";

export interface DrillData {
  state: DrillState;
  items: DrillItem[];
  error: unknown;
  retry: () => void;
  linksOf: (sectionId: string) => PartLink[] | undefined;
  refetchLinks: (sectionId: string) => Promise<PartLink[] | undefined>;
  /** Sections that an open exam now locks. */
  locked: ReadonlySet<string>;
}

function refreshIn(query: { state: { data: SectionTranscript | undefined } }) {
  const data = query.state.data;
  const delay = data === undefined ? null : nextRefreshDelay(data, Date.now());
  return delay === null ? false : Math.min(Math.max(delay, MIN_REFRESH_MS), MAX_TIMER_MS);
}

function useTranscripts(sections: ListeningSection[], enabled: boolean) {
  const api = useApi();
  return useQueries({
    queries: sections.map((section) => ({
      ...transcriptQuery(api, section.sectionId),
      enabled,
      refetchInterval: refreshIn,
    })),
  });
}

/**
 * Drills are made on this device from the transcripts of the newest complete sections.
 * Sections are asked one after another until enough of them have audio to play.
 */
export function useDrillItems(kind: DrillKind): DrillData {
  const sections = useListeningSections();
  const complete = sections.sections.filter((section) => section.complete).slice(0, MAX_ASKED);
  const [reach, setReach] = useState(AT_ONCE);
  const asked = complete.slice(0, reach);
  const queries = useTranscripts(asked, !sections.isPending);
  const waiting = queries.filter((query) => query.isPending).length;
  const playable = queries.filter((query) => (query.data?.audio.length ?? 0) > 0).length;
  const more = sections.isPending
    ? 0
    : Math.min(
        AT_ONCE - waiting,
        MAX_PLAYABLE - playable - waiting,
        complete.length - asked.length,
      );
  if (more > 0) {
    setReach(asked.length + more);
  }

  const locked = new Set<string>();
  const failures: unknown[] = [];
  const items: DrillItem[] = [];
  for (const [index, section] of asked.entries()) {
    const query = queries[index];
    const problem = query?.error == null ? null : transcriptProblem(query.error);
    if (problem === "EXAM_IN_PROGRESS") {
      locked.add(section.sectionId);
      continue;
    }
    if (query?.data === undefined) {
      if (problem === "OTHER") {
        failures.push(query?.error);
      }
      continue;
    }
    items.push(
      ...EXTRACTORS[kind]({
        sectionId: section.sectionId,
        sectionTitle: section.title,
        aiMade: section.source === "ai_made",
        accents: section.accents,
        audioParts: query.data.audio.map((link) => link.part),
        sentences: query.data.sentences,
      }),
    );
  }

  const queryOf = (sectionId: string) =>
    queries[asked.findIndex((section) => section.sectionId === sectionId)];

  const accents = new Set(items.map((item) => (item.kind === "accents" ? item.accent : "")));
  const enough = buildSession(items, 0).length > 0 && (kind !== "accents" || accents.size >= 2);
  const state = (): DrillState => {
    // `more` too: a session must not be built before the last section has been asked.
    if (sections.isPending || waiting > 0 || more > 0) {
      return "loading";
    }
    if (enough) {
      return "ready";
    }
    if ((sections.isError && asked.length === 0) || failures.length > 0) {
      return "error";
    }
    return asked.length > 0 && locked.size === asked.length ? "exam" : "empty";
  };

  return {
    state: state(),
    items,
    error: failures[0] ?? sections.error,
    locked,
    retry: () => {
      sections.refetch();
      for (const query of queries) {
        if (query.isError) {
          void query.refetch();
        }
      }
    },
    // The query's own array: a new one on each render would reload the player every time.
    linksOf: (sectionId) => queryOf(sectionId)?.data?.audio,
    refetchLinks: async (sectionId) => (await queryOf(sectionId)?.refetch())?.data?.audio,
  };
}
