import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ReviewRating } from "../../api/vocabulary";
import { useSettings } from "../../app/settings";
import { systemClock } from "../import/review/audio-env";
import { meaningOf } from "../vocab/text";
import { ChoiceButtons } from "./ChoiceButtons";
import { GameResult } from "./GameResult";
import { PHRASE_SLOW_MS, choiceRating } from "./rate";
import type { GameProps } from "./types";
import { useCounting, useGameHeading, useGameKeys } from "./use-game";
import "./games.css";

export function CollocationMatch({ data, timed, nextDue, onAnswer, onNext }: GameProps) {
  const { t } = useTranslation("games");
  const { language } = useSettings();
  const [startedAt] = useState(() => systemClock.now());
  const [answer, setAnswer] = useState<{
    chosen: string;
    correct: boolean;
    rating: ReviewRating;
  } | null>(null);
  const answered = useRef(false);
  const heading = useGameHeading();
  const counting = useCounting(timed);

  const give = useCallback(
    (chosen: string) => {
      if (answered.current) {
        return;
      }
      answered.current = true;
      const elapsed = Math.max(systemClock.now() - startedAt, 0);
      const correct = data.choices.some((choice) => choice.correct && choice.text === chosen);
      const rating = choiceRating(correct, elapsed, counting, PHRASE_SLOW_MS);
      setAnswer({ chosen, correct, rating });
      onAnswer({ rating, elapsed_ms: elapsed, correct });
    },
    [data.choices, startedAt, counting, onAnswer],
  );
  useGameKeys({ answered: answer !== null, onNext, choices: data.choices, onChoose: give });

  const meaning = meaningOf(data.meaning, language);
  const right = data.choices.find((choice) => choice.correct)?.text ?? "";
  return (
    <div className="vocab-stack">
      <h2 ref={heading} tabIndex={-1}>
        {t("phrase.title")}
      </h2>
      {/* With the word shown, the right phrase is the only one that holds it. */}
      {answer !== null || meaning === null ? <p className="vocab-big">{data.headword}</p> : null}
      {answer === null ? (
        <>
          {meaning === null ? null : <p className="vocab-big">{meaning.text}</p>}
          <ChoiceButtons choices={data.choices} onChoose={give} />
        </>
      ) : (
        <GameResult
          outcome={answer.correct ? "right" : "wrong"}
          chosen={answer.chosen}
          correct={right}
          meaning={data.meaning}
          rating={answer.rating}
          nextDue={nextDue}
          onNext={onNext}
        />
      )}
    </div>
  );
}
