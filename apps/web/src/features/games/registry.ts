import type { ComponentType } from "react";

import type { GameKind } from "../../api/vocabulary";
import { CatchSound } from "./CatchSound";
import { CollocationMatch } from "./CollocationMatch";
import { PatchSentence } from "./PatchSentence";
import { blankWord } from "./sentence";
import type { GameData, GameProps } from "./types";
import { TypeByEar } from "./TypeByEar";

export interface Game {
  canPlay: (data: GameData) => boolean;
  Component: ComponentType<GameProps>;
}

const CHOICES = 4;

const hasSound = (data: GameData): boolean =>
  data.audio_uk_url !== null || data.audio_us_url !== null;

const hasChoices = (data: GameData): boolean =>
  data.choices.length === CHOICES && data.choices.filter((choice) => choice.correct).length === 1;

/** The games that take one card at a time. */
export const GAMES: Partial<Record<GameKind, Game>> = {
  catch_sound: {
    canPlay: (data) => hasSound(data) && hasChoices(data),
    Component: CatchSound,
  },
  type_by_ear: { canPlay: hasSound, Component: TypeByEar },
  patch_sentence: {
    canPlay: (data) =>
      data.sentence !== null &&
      blankWord(data.sentence, data.headword) !== null &&
      hasChoices(data),
    Component: PatchSentence,
  },
  collocation_match: { canPlay: hasChoices, Component: CollocationMatch },
};
