import type { ComponentType } from "react";

import type { GameKind } from "../../api/vocabulary";
import { CatchSound } from "./CatchSound";
import type { GameData, GameProps } from "./types";

export interface Game {
  canPlay: (data: GameData) => boolean;
  Component: ComponentType<GameProps>;
}

const CHOICES = 4;

export const GAMES: Partial<Record<GameKind, Game>> = {
  catch_sound: {
    canPlay: (data) =>
      (data.audio_uk_url !== null || data.audio_us_url !== null) &&
      data.choices.length === CHOICES &&
      data.choices.filter((choice) => choice.correct).length === 1,
    Component: CatchSound,
  },
};
