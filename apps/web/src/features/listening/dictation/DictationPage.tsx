import { EmptyState, ErrorState, LoadingState, OfflineBanner } from "@learn-ielts/ui";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams, useSearchParams } from "react-router";

import { useApi } from "../../../api/context";
import { useSession } from "../../../api/session";
import { Page } from "../../../app/Page";
import { deviceStorage } from "../../../app/preferences";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { NotFoundPage } from "../../coming-soon/NotFoundPage";
import { useSegmentPlayer } from "../player/use-segment-player";
import { transcriptProblem, useSectionTranscript } from "../transcript/use-section-transcript";
import { DictationPractice } from "./DictationPractice";
import { SentenceList } from "./SentenceList";
import { applySaved, chooseLevel, effectiveLevel, readLevel, setChoice } from "./level-store";
import type { LevelNote, LevelState } from "./level-store";
import { flushQueue } from "./queue";
import { useAccountSettings, useSaveSettings } from "../../settings/queries";
import "./dictation.css";

export function DictationPage() {
  const { t } = useTranslation("listening");
  const { sectionId = "" } = useParams();
  const [params, setParams] = useSearchParams();
  const api = useApi();
  const online = useOnlineStatus();
  const me = useSession().data;
  const userId = me?.id ?? "";
  const transcript = useSectionTranscript(sectionId);
  const [levelState, setLevelState] = useState<LevelState>(() =>
    readLevel(deviceStorage(), userId),
  );
  const [note, setNote] = useState<LevelNote | null>(null);

  const { refetch } = transcript;
  const links = useMemo(
    () => transcript.data?.audio.map((link) => ({ part: link.part, url: link.url })),
    [transcript.data],
  );
  const { player, state } = useSegmentPlayer({
    links,
    refetchLinks: async () =>
      (await refetch()).data?.audio.map((link) => ({ part: link.part, url: link.url })),
  });

  useEffect(() => {
    setLevelState(readLevel(deviceStorage(), userId));
  }, [userId]);

  const account = useAccountSettings().data?.data.dictation_level;
  const saveSetting = useSaveSettings();
  useEffect(() => {
    if (account === undefined || userId === "") {
      return;
    }
    const wanted = account === "auto" ? null : account;
    if (readLevel(deviceStorage(), userId).choice !== wanted) {
      setLevelState(setChoice(deviceStorage(), userId, wanted));
    }
  }, [account, userId]);

  // The button that opened a sentence is gone after the change: the heading takes the focus.
  const selectedId = params.get("sentence");
  const shown = useRef(selectedId);
  useEffect(() => {
    if (shown.current !== selectedId) {
      shown.current = selectedId;
      document.querySelector<HTMLElement>("h1")?.focus();
    }
  }, [selectedId]);

  useEffect(() => {
    if (!online || userId === "") {
      return;
    }
    void flushQueue(deviceStorage(), userId, (body, key) => api.saveDictation(body, key));
  }, [online, api, userId]);

  const select = useCallback(
    (sentenceId: string | null) => {
      player.pause();
      setParams(sentenceId === null ? {} : { sentence: sentenceId });
    },
    [player, setParams],
  );

  const sentences = useMemo(
    () =>
      [...(transcript.data?.sentences ?? [])].sort((a, b) => a.part - b.part || a.index - b.index),
    [transcript.data],
  );

  if (transcript.isPending) {
    return (
      <Page title={t("dictation.title")}>
        <LoadingState
          label={t("dictation.loading")}
          retryLabel={t("dictation.retry")}
          onRetry={() => {
            void refetch();
          }}
        />
      </Page>
    );
  }
  if (transcript.isError) {
    const problem = transcriptProblem(transcript.error);
    if (problem === "NOT_FOUND") {
      return <NotFoundPage />;
    }
    return (
      <Page title={t("dictation.title")}>
        {problem === "NO_TRANSCRIPT" ? (
          <EmptyState
            message={t("dictation.noTranscript")}
            action={<Link to="/library">{t("dictation.toLibrary")}</Link>}
          />
        ) : problem === "EXAM_IN_PROGRESS" ? (
          <ErrorState kind="fixable" title={t("dictation.examInProgress")}>
            <Link to="/library">{t("dictation.toLibrary")}</Link>
          </ErrorState>
        ) : (
          <QueryError
            error={transcript.error}
            onRetry={() => {
              void refetch();
            }}
          />
        )}
      </Page>
    );
  }

  const index = sentences.findIndex((sentence) => sentence.id === selectedId);
  const sentence = index >= 0 ? sentences[index] : undefined;
  return (
    <Page title={t("dictation.title")}>
      {!online ? <OfflineBanner>{t("dictation.offline")}</OfflineBanner> : null}
      {sentences.length === 0 ? (
        <EmptyState message={t("dictation.empty")} />
      ) : sentence === undefined ? (
        <>
          <p>{t("dictation.lead")}</p>
          <SentenceList sentences={sentences} onSelect={select} />
        </>
      ) : (
        <DictationPractice
          key={sentence.id}
          sectionId={sectionId}
          userId={userId}
          sentence={sentence}
          level={effectiveLevel(levelState)}
          note={note}
          player={player}
          playing={state.playing}
          isLast={index === sentences.length - 1}
          onChoose={(level) => {
            setLevelState(chooseLevel(deviceStorage(), userId, level));
            void saveSetting({ dictation_level: level }, { rollback: false });
            setNote(null);
          }}
          onUndo={(undo) => {
            setLevelState(chooseLevel(deviceStorage(), userId, undo.previous));
            void saveSetting({ dictation_level: undo.previous }, { rollback: false });
            setNote(null);
          }}
          onSaved={(saved) => {
            const next = applySaved(deviceStorage(), userId, saved);
            setLevelState(next.state);
            setNote(next.note);
            if (next.state.choice === null && account !== undefined && account !== "auto") {
              void saveSetting({ dictation_level: "auto" }, { rollback: false });
            }
          }}
          onNext={() => {
            select(sentences[index + 1]?.id ?? null);
          }}
          onBack={() => {
            select(null);
          }}
        />
      )}
    </Page>
  );
}
