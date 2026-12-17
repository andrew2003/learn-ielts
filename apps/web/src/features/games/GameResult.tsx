import { Button, Icon, SegmentedControl } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { LocalizedText, NextDue, ReviewRating } from "../../api/vocabulary";
import { useSettings } from "../../app/settings";
import { systemClock } from "../import/review/audio-env";
import { RATINGS } from "../vocab/Flashcard";
import { dueText, meaningOf } from "../vocab/text";

export type Outcome = "right" | "almost" | "wrong" | "timeout";

const ICONS = { right: "success", almost: "warning", wrong: "error", timeout: "error" } as const;

interface GameResultProps {
  outcome: Outcome;
  typed?: string;
  chosen?: string | null;
  correct: string;
  meaning: LocalizedText;
  rating: ReviewRating;
  nextDue: NextDue | null;
  /** Only a typed answer can have its rating changed. */
  onRate?: (rating: ReviewRating) => void;
  onNext: () => void;
}

export function GameResult({
  outcome,
  typed,
  chosen,
  correct,
  meaning,
  rating,
  nextDue,
  onRate,
  onNext,
}: GameResultProps) {
  const { t } = useTranslation("games");
  const { t: vocab } = useTranslation("vocab");
  const { language } = useSettings();
  const next = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    next.current?.focus();
  }, []);
  const shown = meaningOf(meaning, language);
  return (
    <div className="vocab-stack">
      <p role="status" className="vocab-row">
        <Icon name={ICONS[outcome]} />
        <strong>{t(`result.${outcome}`)}</strong>
      </p>
      {typed === undefined ? null : <p>{t("result.typed", { word: typed })}</p>}
      {chosen === undefined || chosen === null ? null : (
        <p>{t("result.chosen", { word: chosen })}</p>
      )}
      <p>{t("result.correct", { word: correct })}</p>
      {shown === null ? null : <p>{shown.text}</p>}
      <p>{t("result.countedAs", { rating: vocab(`rating.${rating}`) })}</p>
      {onRate === undefined ? null : (
        <SegmentedControl
          label={t("result.rating")}
          name="game-rating"
          value={rating}
          onChange={onRate}
          options={RATINGS.map((value) => ({ value, label: vocab(`rating.${value}`) }))}
        />
      )}
      {nextDue === null ? null : (
        <p className="vocab-muted">
          {t("result.nextDue", { when: dueText(nextDue[rating], systemClock.now(), language) })}
        </p>
      )}
      <div>
        <Button
          ref={next}
          onClick={onNext}
          onKeyDown={(event) => {
            // A held Enter that checked the answer must not also leave the result.
            if (event.repeat) {
              event.preventDefault();
            }
          }}
        >
          {t("result.next")}
        </Button>
      </div>
    </div>
  );
}
