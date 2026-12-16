import { Button, Icon, ProgressBar } from "@learn-ielts/ui";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ReviewRating } from "../../api/vocabulary";
import { useSettings } from "../../app/settings";
import { systemClock } from "../import/review/audio-env";
import { dueText, meaningOf } from "../vocab/text";
import { useWordAudio } from "../vocab/use-word-audio";
import { ANSWER_LIMIT_MS, choiceRating } from "./rate";
import type { GameProps } from "./types";
import "./games.css";

const TICK_MS = 200;

export function CatchSound({ data, timed, nextDue, onAnswer, onUnplayable, onNext }: GameProps) {
  const { t } = useTranslation("games");
  const { language, shortcuts } = useSettings();
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [left, setLeft] = useState(ANSWER_LIMIT_MS);
  const [hidden, setHidden] = useState(() => document.visibilityState === "hidden");
  const [answer, setAnswer] = useState<{
    chosen: string | null;
    correct: boolean;
    rating: ReviewRating;
  } | null>(null);
  const answered = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const next = useRef<HTMLButtonElement>(null);
  const untimed = useRef(!timed);
  const audio = useWordAudio(data.audio_uk_url ?? data.audio_us_url, true, () => {
    setStartedAt((old) => old ?? systemClock.now());
  });
  const counting = timed && !hidden;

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
    heading.current?.focus();
  }, []);

  useEffect(() => {
    if (audio.failed && !answered.current) {
      onUnplayable();
    }
  }, [audio.failed, onUnplayable]);

  useEffect(() => {
    // Once the page was hidden, this question stays without a timer.
    const watch = () => {
      if (document.visibilityState === "hidden") {
        setHidden(true);
      }
    };
    document.addEventListener("visibilitychange", watch);
    return () => {
      document.removeEventListener("visibilitychange", watch);
    };
  }, []);
  untimed.current = !counting;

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

  useEffect(() => {
    if (answer !== null) {
      next.current?.focus();
    }
  }, [answer]);

  useEffect(() => {
    if (!shortcuts) {
      return undefined;
    }
    const onKey = (event: KeyboardEvent) => {
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (
        event.repeat ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        target?.closest("input, textarea, select, [role=dialog]")
      ) {
        return;
      }
      if (answer !== null) {
        if (event.key === "Enter" && !target?.closest("button, a[href], [role=tab]")) {
          event.preventDefault();
          onNext();
        }
        return;
      }
      const choice = data.choices[Number(event.key) - 1];
      if (choice !== undefined) {
        event.preventDefault();
        give(choice.text);
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
    };
  }, [shortcuts, answer, data.choices, give, onNext]);

  const meaning = meaningOf(data.meaning, language);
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
      {timed && !hidden && answer === null && startedAt !== null ? (
        <div className="game-timer">
          <p role="status">{t("catch.time", { seconds: ANSWER_LIMIT_MS / 1000 })}</p>
          <p aria-hidden="true">{Math.ceil(left / 1000)}</p>
          <div className="game-timer__bar">
            <ProgressBar label={t("catch.left")} value={left} max={ANSWER_LIMIT_MS} />
          </div>
        </div>
      ) : null}
      {answer === null ? (
        <div className="game-choices" role="group" aria-label={t("catch.choices")}>
          {data.choices.map((choice, index) => (
            <Button
              key={choice.text}
              variant="secondary"
              disabled={startedAt === null}
              onClick={() => {
                give(choice.text);
              }}
            >
              <span className="game-choices__number">{index + 1}</span> {choice.text}
            </Button>
          ))}
        </div>
      ) : (
        <div className="vocab-stack">
          <p role="status" className="vocab-row">
            <Icon name={answer.correct ? "success" : "error"} />
            <strong>
              {t(
                answer.correct
                  ? "catch.right"
                  : answer.chosen === null
                    ? "catch.timeout"
                    : "catch.wrong",
              )}
            </strong>
          </p>
          {answer.chosen === null ? null : <p>{t("catch.chosen", { word: answer.chosen })}</p>}
          <p>{t("catch.correct", { word: data.headword })}</p>
          {meaning === null ? null : <p>{meaning.text}</p>}
          {nextDue === null ? null : (
            <p className="vocab-muted">
              {t("catch.nextDue", {
                when: dueText(nextDue[answer.rating], systemClock.now(), language),
              })}
            </p>
          )}
          <div>
            <Button ref={next} onClick={onNext}>
              {t("catch.next")}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
