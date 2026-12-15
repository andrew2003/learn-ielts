import { useCallback, useEffect, useRef, useState } from "react";

import { audioEnv } from "../../import/review/audio-env";
import type { AudioLike } from "../../import/review/audio-env";
import type { PlayerState, SegmentPlayer } from "../player/segment-player";

export type CompareMode = "idle" | "model" | "take" | "both_model" | "both_take";

export interface ModelSegment {
  part: number;
  startMs: number;
  endMs: number;
}

/** Plays the model sentence, a take, or the model and then the take. */
export function useCompare(player: SegmentPlayer, model: ModelSegment | undefined) {
  const [mode, setMode] = useState<CompareMode>("idle");
  const takeAudio = useRef<AudioLike | null>(null);
  const afterModel = useRef<string | null>(null);
  const cleanup = useRef<(() => void) | null>(null);

  const dropTake = useCallback(() => {
    cleanup.current?.();
    cleanup.current = null;
    takeAudio.current?.pause();
    takeAudio.current = null;
  }, []);

  const playTakeUrl = useCallback(
    (url: string, next: CompareMode) => {
      dropTake();
      const audio = audioEnv.createAudio();
      audio.src = url;
      const onEnded = () => {
        setMode("idle");
      };
      audio.addEventListener("ended", onEnded);
      cleanup.current = () => {
        audio.removeEventListener("ended", onEnded);
      };
      takeAudio.current = audio;
      setMode(next);
      audio.play().catch(() => {
        setMode("idle");
      });
    },
    [dropTake],
  );

  useEffect(() => {
    return player.onChange((state: PlayerState) => {
      if (state.playing || !state.ended) {
        return;
      }
      const url = afterModel.current;
      afterModel.current = null;
      if (url !== null) {
        playTakeUrl(url, "both_take");
      } else {
        setMode((old) => (old === "model" ? "idle" : old));
      }
    });
  }, [player, playTakeUrl]);

  useEffect(() => dropTake, [dropTake]);

  const playModel = useCallback(
    (url: string | null = null) => {
      if (model === undefined) {
        return;
      }
      dropTake();
      afterModel.current = url;
      setMode(url === null ? "model" : "both_model");
      void player.playSegment(model);
    },
    [player, model, dropTake],
  );

  const playTake = useCallback(
    (url: string) => {
      player.pause();
      afterModel.current = null;
      playTakeUrl(url, "take");
    },
    [player, playTakeUrl],
  );

  const stop = useCallback(() => {
    afterModel.current = null;
    player.pause();
    dropTake();
    setMode("idle");
  }, [player, dropTake]);

  return { mode, playModel, playTake, stop };
}
