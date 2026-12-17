import { Button, Icon, ProgressBar } from "@learn-ielts/ui";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ReviewRating } from "../../api/vocabulary";
import { systemClock } from "../import/review/audio-env";
import { useWordAudio } from "../vocab/use-word-audio";
import { ChoiceButtons } from "./ChoiceButtons";
import { GameResult } from "./GameResult";
import { ANSWER_LIMIT_MS, choiceRating } from "./rate";
import type { GameProps } from "./types";
import { useCounting, useGameHeading, useGameKeys } from "./use-game";
import "./games.css";

const TICK_MS = 200;

export function CatchSound({ data, timed, nextDue, onAnswer, onUnplayable, onNext }: GameProps) {
  const { t } = useTranslation("games");
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [left, setLeft] = useState(ANSWER_LIMIT_MS);
  const [answer, setAnswer] = useState<{
    chosen: string | null;
    correct: boolean;
    rating: ReviewRating;
  } | null>(null);
  const answered = useRef(false);
  const heading = useGameHeading();
  const counting = useCounting(timed);
  const untimed = useRef(!timed);
  untimed.current = !counting;
  const audio = useWordAudio(data.audio_uk_url ?? data.audio_us_url, true, () => {
    setStartedAt((old) => old ?? systemClock.now());
  });

  const give = useCallback(
    (chosen: string | null) => {
      if (answered.current || startedAt === null) {
        return;
      }
      answered.current = true;
      const elapsed = Math.max(systemClock.now() - startedAt, 0);
      const correct = data.choices.some((choice) => choice.correct && choice.text === chosen);
      const rating = choiceRating(correct, elapsed, !untimed.current);
      setAnswer({ chosen, correct, rating });
      onAnswer({ rating, elapsed_ms: elapsed, correct });
    },
    [data.choices, onAnswer, startedAt],
  );

  useEffect(() => {
    if (audio.failed && !answered.current) {
      onUnplayable();
    }
  }, [audio.failed, onUnplayable]);

  useEffect(() => {
    if (!counting || startedAt === null || answer !== null) {
      return undefined;
    }
    const timer = systemClock.setInterval(() => {
      const rest = ANSWER_LIMIT_MS - (systemClock.now() - startedAt);
      setLeft(Math.max(rest, 0));
      if (rest <= 0) {
        give(null);
      }
    }, TICK_MS);
    return () => {
      systemClock.clearInterval(timer);
    };
  }, [counting, startedAt, answer, give]);

  useGameKeys({ answered: answer !== null, onNext, choices: data.choices, onChoose: give });

  return (
    <div className="vocab-stack">
      <h2 ref={heading} tabIndex={-1}>
        {t("catch.title")}
      </h2>
      <div>
        <Button variant="secondary" onClick={audio.play}>
          <Icon name="play" /> {t(startedAt === null ? "catch.play" : "catch.replay")}
        </Button>
      </div>
      {audio.blocked && startedAt === null ? <p>{t("catch.pressPlay")}</p> : null}
      {counting && answer === null && startedAt !== null ? (
        <div className="game-timer">
          <p role="status">{t("catch.time", { seconds: ANSWER_LIMIT_MS / 1000 })}</p>
          <p aria-hidden="true">{Math.ceil(left / 1000)}</p>
          <div className="game-timer__bar">
            <ProgressBar label={t("catch.left")} value={left} max={ANSWER_LIMIT_MS} />
          </div>
        </div>
      ) : null}
      {answer === null ? (
        <ChoiceButtons choices={data.choices} disabled={startedAt === null} onChoose={give} />
      ) : (
        <GameResult
          outcome={answer.correct ? "right" : answer.chosen === null ? "timeout" : "wrong"}
          chosen={answer.chosen}
          correct={data.headword}
          meaning={data.meaning}
          rating={answer.rating}
          nextDue={nextDue}
          onNext={onNext}
        />
      )}
    </div>
  );
}
