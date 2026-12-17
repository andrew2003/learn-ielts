import { Button, EmptyState, LoadingState, Notice, SegmentedControl } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../../api/context";
import { ApiError } from "../../../api/errors";
import type { Card, CardClips, CardContextInput, WordClip } from "../../../api/vocabulary";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { isLocked, orLocked, vocabKeys } from "../query";
import { MarkedSentence } from "./MarkedSentence";
import { ClipPlayer } from "./ClipPlayer";
import { SaveOutcome } from "./SaveOutcome";
import { useSaveSentence } from "./use-save-sentence";
import { YouGlish } from "./YouGlish";

const ACCENTS = ["british", "american", "australian"] as const;
export type Accent = (typeof ACCENTS)[number];
type AccentChoice = Accent | "all";
const MAX_SENTENCE = 500;

interface SectionProps {
  card: Card;
  onCard: (card: Card) => void;
  onLocked: () => void;
}

function SaveClip({ clip, save }: { clip: WordClip; save: ReturnType<typeof useSaveSentence> }) {
  const { t } = useTranslation("vocab");
  const body: CardContextInput = {
    sentence: clip.text,
    source_kind: "listening",
    section_id: clip.section_id,
    start_ms: clip.start_ms,
    end_ms: clip.end_ms,
  };
  const tooLong = clip.text.length > MAX_SENTENCE;
  return (
    <>
      <div>
        <Button
          variant="secondary"
          loading={save.busy}
          disabled={tooLong}
          onClick={() => {
            void save.save(body);
          }}
        >
          {t("heard.save")}
        </Button>
      </div>
      {tooLong ? <p>{t("heard.tooLong")}</p> : null}
      <SaveOutcome state={save.stateFor(body)} />
    </>
  );
}

function Clips({ card, onCard, onLocked }: SectionProps) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const online = useOnlineStatus();
  const [accent, setAccent] = useState<AccentChoice>("all");
  const [index, setIndex] = useState(0);
  const [slow, setSlow] = useState(false);
  const [repeat, setRepeat] = useState(false);
  const [broken, setBroken] = useState(false);
  const [autoPlay, setAutoPlay] = useState(false);
  const retried = useRef(false);
  const save = useSaveSentence(card.id, onCard, onLocked);
  const query = useQuery({
    queryKey: vocabKeys.clips(card.id),
    queryFn: () => orLocked(api.getCardClips(card.id)),
    gcTime: 0,
    // A new read shuffles the clips, so only the learner or a broken link asks again.
    staleTime: Number.POSITIVE_INFINITY,
  });
  const locked = query.data !== undefined && isLocked(query.data);
  useEffect(() => {
    if (locked) {
      onLocked();
    }
  }, [locked, onLocked]);

  if (query.error instanceof ApiError && query.error.status === 404) {
    return <EmptyState message={t("card.notFound")} />;
  }
  const retry = () => void query.refetch();
  if (query.data === undefined) {
    if (!online) {
      return <p role="status">{t("heard.offline")}</p>;
    }
    return query.isError ? (
      <QueryError error={query.error} onRetry={retry} />
    ) : (
      <LoadingState label={t("heard.loading")} retryLabel={t("retry")} onRetry={retry} />
    );
  }
  if (isLocked(query.data)) {
    return null;
  }
  const data: CardClips = query.data;
  const present = ACCENTS.filter((value) => data.items.some((clip) => clip.accent === value));
  const chosen: AccentChoice = accent !== "all" && present.includes(accent) ? accent : "all";
  const clips = data.items.filter((clip) => chosen === "all" || clip.accent === chosen);
  const clip = clips[index % Math.max(clips.length, 1)];

  const show = (next: number) => {
    setIndex(next);
    setAutoPlay(false);
    setBroken(false);
    retried.current = false;
  };
  const another = () => {
    if (index + 1 < clips.length) {
      show(index + 1);
      return;
    }
    show(0);
    void query.refetch();
  };
  const fail = () => {
    if (retried.current) {
      setBroken(true);
      return;
    }
    retried.current = true;
    if (!online) {
      setBroken(true);
      return;
    }
    setAutoPlay(true);
    void query.refetch().then((read) => {
      if (read.isError) {
        setBroken(true);
      }
    });
  };

  return (
    <>
      {present.length === 0 ? null : (
        <SegmentedControl<AccentChoice>
          label={t("heard.accents")}
          value={chosen}
          options={(["all", ...present] as const).map((value) => ({
            value,
            label: t(`heard.accent.${value}`),
          }))}
          onChange={(value) => {
            setAccent(value);
            show(0);
          }}
        />
      )}
      {clip === undefined ? (
        <p>{t("heard.none")}</p>
      ) : (
        <div className="vocab-card">
          <p className="vocab-muted">
            {clip.test_title}
            {ACCENTS.some((value) => value === clip.accent)
              ? ` · ${t(`heard.accent.${String(clip.accent)}`)}`
              : null}
          </p>
          <blockquote className="vocab-quote">
            <MarkedSentence text={clip.text} word={card.headword} />
          </blockquote>
          <ClipPlayer
            key={`${String(query.dataUpdatedAt)}:${chosen}:${String(index)}`}
            clip={clip}
            slow={slow}
            repeat={repeat}
            autoPlay={autoPlay}
            onSlow={() => {
              setSlow(!slow);
            }}
            onRepeat={() => {
              setRepeat(!repeat);
            }}
            onAnother={another}
            onPlayed={() => {
              retried.current = false;
            }}
            onFail={fail}
          />
          {broken ? (
            <Notice kind="error">
              <p role="alert">{t("heard.audioFailed")}</p>
              <Button
                variant="secondary"
                onClick={() => {
                  retried.current = false;
                  setBroken(false);
                  setAutoPlay(false);
                  void query.refetch();
                }}
              >
                {t("retry")}
              </Button>
            </Notice>
          ) : null}
          <SaveClip clip={clip} save={save} />
        </div>
      )}
      <YouGlish
        allowed={data.youglish_allowed}
        card={card}
        accent={chosen === "all" ? null : chosen}
        onCard={onCard}
        onLocked={onLocked}
      />
    </>
  );
}

/** Real audio that says the word: the learner's own tests first, then YouGlish apart from them. */
export function HeardSection(props: SectionProps) {
  const { t } = useTranslation("vocab");
  const [asked, setAsked] = useState(false);
  const titleId = useId();
  return (
    <section className="vocab-stack" aria-labelledby={titleId}>
      <h2 id={titleId}>{t("heard.title")}</h2>
      {asked ? (
        <Clips {...props} />
      ) : (
        <div>
          <Button
            variant="secondary"
            onClick={() => {
              setAsked(true);
            }}
          >
            {t("heard.load")}
          </Button>
        </div>
      )}
    </section>
  );
}
