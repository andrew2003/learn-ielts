import type { NextDue, ReviewRating } from "../../api/vocabulary";
import { GameResult } from "./GameResult";
import type { Verdict } from "./rate";
import type { GameData } from "./types";

export interface TypedAnswer {
  value: string;
  verdict: Verdict;
  rating: ReviewRating;
}

interface TypedResultProps {
  data: GameData;
  answer: TypedAnswer;
  nextDue: NextDue | null;
  onRate: (rating: ReviewRating) => void;
  onNext: () => void;
}

export function TypedResult({ data, answer, nextDue, onRate, onNext }: TypedResultProps) {
  return (
    <GameResult
      outcome={answer.verdict === "exact" ? "right" : answer.verdict}
      typed={answer.value}
      correct={data.headword}
      meaning={data.meaning}
      rating={answer.rating}
      nextDue={nextDue}
      onRate={onRate}
      onNext={onNext}
    />
  );
}
