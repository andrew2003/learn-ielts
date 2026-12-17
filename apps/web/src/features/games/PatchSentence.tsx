import { Button } from "@learn-ielts/ui";
import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ReviewRating } from "../../api/vocabulary";
import { useSettings } from "../../app/settings";
import { systemClock } from "../import/review/audio-env";
import { meaningOf } from "../vocab/text";
import { ChoiceButtons } from "./ChoiceButtons";
import { GameResult } from "./GameResult";
import { PATCH_CHOICE_SLOW_MS, PATCH_SENTENCE, choiceRating } from "./rate";
import { blankWord } from "./sentence";
import type { GameProps } from "./types";
import { TypedForm } from "./TypedForm";
import { TypedResult } from "./TypedResult";
import { useCounting, useGameHeading, useGameKeys } from "./use-game";
import { useTypedAnswer } from "./use-typed-answer";
import "./games.css";

interface Chosen {
  text: string;
  correct: boolean;
  rating: ReviewRating;
}

export function PatchSentence(props: GameProps) {
  const { data, timed, nextDue, onAnswer, onRerate, onNext } = props;
  const { t } = useTranslation("games");
  const { language } = useSettings();
  const [startedAt] = useState(() => systemClock.now());
  const [byChoice, setByChoice] = useState(false);
  const [chosen, setChosen] = useState<Chosen | null>(null);
  const picked = useRef(false);
  const heading = useGameHeading();
  const counting = useCounting(timed);
  const typed = useTypedAnswer({
    headword: data.headword,
    startedAt,
    counting,
    timing: PATCH_SENTENCE,
    onAnswer,
    onRerate,
  });

  const choose = useCallback(
    (text: string) => {
      if (picked.current) {
        return;
      }
      picked.current = true;
      const elapsed = Math.max(systemClock.now() - startedAt, 0);
      const correct = data.choices.some((choice) => choice.correct && choice.text === text);
      const rating = choiceRating(correct, elapsed, counting, PATCH_CHOICE_SLOW_MS);
      setChosen({ text, correct, rating });
      onAnswer({ rating, elapsed_ms: elapsed, correct });
    },
    [data.choices, startedAt, counting, onAnswer],
  );

  const answered = typed.answer !== null || chosen !== null;
  useGameKeys({
    answered,
    onNext,
    ...(byChoice ? { choices: data.choices, onChoose: choose } : {}),
  });

  const meaning = meaningOf(data.meaning, language);
  const question = () => {
    if (typed.answer !== null) {
      return (
        <TypedResult
          data={data}
          answer={typed.answer}
          nextDue={nextDue}
          onRate={typed.rerate}
          onNext={onNext}
        />
      );
    }
    if (chosen !== null) {
      return (
        <GameResult
          outcome={chosen.correct ? "right" : "wrong"}
          chosen={chosen.text}
          correct={data.headword}
          meaning={data.meaning}
          rating={chosen.rating}
          nextDue={nextDue}
          onNext={onNext}
        />
      );
    }
    if (byChoice) {
      return <ChoiceButtons choices={data.choices} takeFocus onChoose={choose} />;
    }
    return (
      <>
        <TypedForm onSubmit={typed.submit} />
        <div>
          <Button
            variant="secondary"
            onClick={() => {
              setByChoice(true);
            }}
          >
            {t("patch.choices")}
          </Button>
        </div>
      </>
    );
  };
  return (
    <div className="vocab-stack">
      <h2 ref={heading} tabIndex={-1}>
        {t("patch.title")}
      </h2>
      <p className="vocab-big">{blankWord(data.sentence ?? "", data.headword)}</p>
      {/* The result says the meaning again, so it is here only while the question is open. */}
      {answered || meaning === null ? null : <p>{meaning.text}</p>}
      {question()}
    </div>
  );
}
