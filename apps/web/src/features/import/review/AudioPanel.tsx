import { LoadingState, SegmentedControl } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type {
  AudioMap,
  AudioMapItem,
  ImportState,
  PreviewQuestion,
  SectionPreview,
} from "../../../api/content";
import { useApi } from "../../../api/context";
import { QueryError } from "../../../app/QueryError";
import { audioKey } from "../AudioMapEditor";
import { importKey } from "../TestChoice";
import { PartAudio } from "./PartAudio";
import { audioEnv } from "./audio-env";
import type { NewOp } from "./edit-queue";
import { PartPlayer } from "./part-player";
import type { PartSource } from "./part-player";
import { sourceToPlay } from "./playback";
import { isPoorMatch } from "./review-model";
import { useMediaLinks } from "./use-media-links";

export interface AudioPanelProps {
  importId: string;
  view: SectionPreview;
  /** The picked question, and a counter that changes at every pick. */
  pick: { question: PreviewQuestion | undefined; tick: number } | null;
  enqueue: (op: NewOp) => void;
  partErrors: ReadonlyMap<number, string>;
  errorText: (code: string) => string;
}

/** The files of a part: of any test for a single test, of the lowest chosen test for a book. */
export function filesOf(map: AudioMap, state: ImportState, part: number): AudioMapItem[] {
  const items = map.items.filter((item) => item.part === part && item.test !== null);
  if (state.kind !== "book") {
    return items;
  }
  const lowest = Math.min(...state.selected_tests);
  return items.filter((item) => item.test === lowest);
}

const sourcesOf = (items: AudioMapItem[]): PartSource[] =>
  items.map((item) => ({ fileId: item.file_id, durationMs: item.duration_ms ?? null }));

export function AudioPanel({
  importId,
  view,
  pick,
  enqueue,
  partErrors,
  errorText,
}: AudioPanelProps) {
  const { t } = useTranslation("import-review");
  const api = useApi();
  const map = useQuery({
    queryKey: audioKey(importId),
    queryFn: () => api.getAudioMap(importId),
    retry: false,
  });
  const state = useQuery({
    queryKey: importKey(importId),
    queryFn: () => api.getImport(importId),
    retry: false,
  });
  const partNumbers = view.parts.map((part) => part.part);
  const [active, setActive] = useState(partNumbers[0] ?? 1);
  const [cutAway, setCutAway] = useState<number | null>(null);
  const [marked, setMarked] = useState<{
    part: number;
    start_ms: number;
    end_ms: number;
    text: string;
    poor: boolean;
  } | null>(null);
  const players = useRef(new Map<number, PartPlayer>());
  const refetchLinks = useRef<() => void>(() => undefined);

  const playerFor = (part: number): PartPlayer => {
    let player = players.current.get(part);
    if (player === undefined) {
      player = new PartPlayer({
        createAudio: () => audioEnv.createAudio(),
        onLinkFailed: () => {
          refetchLinks.current();
        },
      });
      players.current.set(part, player);
    }
    return player;
  };

  const items = (part: number): AudioMapItem[] =>
    map.data === undefined || state.data === undefined ? [] : filesOf(map.data, state.data, part);

  useLayoutEffect(() => {
    for (const part of view.parts) {
      const files = items(part.part);
      if (files.length > 0) {
        playerFor(part.part).configure(sourcesOf(files), part.playback);
      }
    }
  });

  useEffect(() => {
    const all = players.current;
    return () => {
      for (const player of all.values()) {
        player.dispose();
      }
      all.clear();
    };
  }, []);

  useEffect(() => {
    for (const [part, player] of players.current) {
      if (part !== active) {
        player.pause();
      }
    }
  }, [active]);

  useEffect(() => {
    setCutAway(null);
    setMarked(null);
    const question = pick?.question;
    const evidence = question?.evidence;
    if (question === undefined || evidence === undefined) {
      return;
    }
    const part = view.parts.find((entry) => entry.part === question.part);
    if (part === undefined || items(question.part).length === 0) {
      return;
    }
    const play = sourceToPlay(part.playback, evidence.start_ms);
    if (play === null) {
      setCutAway(question.number);
      return;
    }
    setActive(question.part);
    playerFor(question.part).seek(play);
    setMarked({
      part: question.part,
      start_ms: evidence.start_ms,
      end_ms: evidence.end_ms,
      text: evidence.text,
      poor: isPoorMatch(question),
    });
  }, [pick?.tick]);

  const files = items(active);
  const links = useMediaLinks(
    importId,
    active,
    files.map((item) => item.file_id),
  );
  refetchLinks.current = () => {
    void links.query.refetch();
  };
  const { urls } = links;
  useEffect(() => {
    playerFor(active).setUrls(urls);
  }, [urls, active]);

  if (map.isPending || state.isPending) {
    return (
      <LoadingState label={t("panel.loading")} retryLabel={t("states.retry", { ns: "app" })} />
    );
  }
  if (map.isError || state.isError) {
    return (
      <QueryError
        error={map.error ?? state.error}
        onRetry={() => {
          void map.refetch();
          void state.refetch();
        }}
      />
    );
  }

  const plan = view.parts.find((entry) => entry.part === active)?.playback;
  const hint = view.warnings.find(
    (warning) => warning.code === "NO_READING_TIME" && warning.part === active,
  )?.suggestion;
  const code = partErrors.get(active);
  return (
    <section className="review-audio" aria-label={t("panel.title")}>
      <h2 className="review-audio__title">{t("panel.title")}</h2>
      <SegmentedControl<string>
        label={t("panel.parts")}
        value={String(active)}
        options={partNumbers.map((number) => ({
          value: String(number),
          label: t("panel.part", { part: number }),
        }))}
        onChange={(value) => {
          setActive(Number(value));
        }}
      />
      {cutAway === null ? null : (
        <p className="review-audio__note" role="status">
          {t("panel.cutAway", { n: cutAway })}
        </p>
      )}
      {files.length === 0 || plan === undefined ? (
        <p className="review-audio__note">{t("panel.noAudio")}</p>
      ) : (
        <PartAudio
          key={active}
          part={active}
          plan={plan}
          sources={sourcesOf(files)}
          urls={urls}
          player={playerFor(active)}
          evidence={marked?.part === active ? marked : null}
          hint={hint === undefined ? null : { at_ms: hint.at_ms, duration_ms: hint.duration_ms }}
          enqueue={enqueue}
          errorText={code === undefined ? null : errorText(code)}
          linksFailed={links.query.isError}
          onRetryLinks={() => {
            void links.query.refetch();
          }}
        />
      )}
    </section>
  );
}
