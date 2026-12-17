import type { GameChoice, LocalizedText, NextDue, ReviewRating } from "../../api/vocabulary";

/** What a game needs, from a queue item or from a round. */
export interface GameData {
  headword: string;
  pos: string | null;
  meaning: LocalizedText;
  sentence: string | null;
  audio_uk_url: string | null;
  audio_us_url: string | null;
  choices: GameChoice[];
  synonyms: string[];
}

export interface GameAnswer {
  rating: ReviewRating;
  elapsed_ms: number;
  correct: boolean;
}

export interface GameProps {
  data: GameData;
  timed: boolean;
  /** Dates of the ratings in a session; null in a round and on an extra try. */
  nextDue: NextDue | null;
  onAnswer: (answer: GameAnswer) => void;
  /** The learner changed the rating of the answer just given. */
  onRerate: (rating: ReviewRating) => void;
  /** The game cannot be played with this data; nothing is rated. */
  onUnplayable: () => void;
  onNext: () => void;
}
