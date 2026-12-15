import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import type { TranscriptSentence } from "../../../api/learning";
import type { PlayerState, SegmentPlayer } from "../player/segment-player";
import { initialToolState, loopRange, neighbour, toolReducer } from "./sentence-state";
import { readToolSettings, writeToolSettings } from "./tool-settings";

const SEEK_MS = 3000;

export function useSentenceTool(
  sentences: readonly TranscriptSentence[],
  player: SegmentPlayer,
  playerState: PlayerState,
) {
  const [tool, dispatch] = useReducer(toolReducer, initialToolState);
  const [settings, setSettings] = useState(() => readToolSettings());
  const latest = useRef({ tool, sentences });
  latest.current = { tool, sentences };

  const firstRate = useRef(settings.rate);
  useEffect(() => {
    player.setRate(firstRate.current);
  }, [player]);

  const range = useMemo(() => {
    const made = loopRange(sentences, tool.aId, tool.bId);
    return made !== null && "range" in made ? made.range : null;
  }, [sentences, tool.aId, tool.bId]);
  const loopOn = useRef(false);
  useEffect(() => {
    if (range !== null) {
      loopOn.current = true;
      player.seek(range.part, range.startMs);
      player.setLoop(range.startMs, range.endMs);
      void player.play();
    } else if (loopOn.current) {
      loopOn.current = false;
      const { tool: now, sentences: all } = latest.current;
      const sentence = now.repeat ? all.find((item) => item.id === now.currentId) : undefined;
      if (sentence === undefined) {
        player.clearLoop();
      } else {
        player.setLoop(sentence.start_ms, sentence.end_ms);
      }
    }
  }, [player, range]);

  const playSentence = useCallback(
    (sentence: TranscriptSentence) => {
      dispatch({ type: "select", id: sentence.id });
      void player.playSegment(
        { part: sentence.part, startMs: sentence.start_ms, endMs: sentence.end_ms },
        { loop: latest.current.tool.repeat },
      );
    },
    [player],
  );

  const current = sentences.find((sentence) => sentence.id === tool.currentId);
  const active = useMemo(() => {
    if (playerState.playing && playerState.part !== null) {
      const at = sentences.find(
        (sentence) =>
          sentence.part === playerState.part &&
          playerState.positionMs >= sentence.start_ms &&
          playerState.positionMs < sentence.end_ms,
      );
      if (at !== undefined) {
        return at.id;
      }
    }
    return tool.currentId;
  }, [sentences, playerState.playing, playerState.part, playerState.positionMs, tool.currentId]);

  const step = useCallback(
    (delta: 1 | -1) => {
      const target = neighbour(latest.current.sentences, latest.current.tool.currentId, delta);
      if (target !== undefined) {
        playSentence(target);
      }
    },
    [playSentence],
  );

  const toggleRepeat = useCallback(() => {
    const { tool: now, sentences: all } = latest.current;
    dispatch({ type: "toggleRepeat" });
    const sentence = all.find((item) => item.id === now.currentId);
    if (sentence === undefined || now.aId !== null) {
      return;
    }
    if (now.repeat) {
      player.clearLoop(sentence.end_ms);
    } else {
      player.setLoop(sentence.start_ms, sentence.end_ms);
    }
  }, [player]);

  const setRate = useCallback(
    (rate: number) => {
      player.setRate(rate);
      setSettings((old) => {
        const next = { ...old, rate };
        writeToolSettings(next);
        return next;
      });
    },
    [player],
  );

  const stepRate = useCallback(
    (rates: readonly number[], delta: 1 | -1) => {
      const at = rates.indexOf(player.state.rate);
      const next = rates[Math.min(rates.length - 1, Math.max(0, (at < 0 ? 0 : at) + delta))];
      if (next !== undefined) {
        setRate(next);
      }
    },
    [player, setRate],
  );

  const setShowText = useCallback((showText: boolean) => {
    setSettings((old) => {
      const next = { ...old, showText };
      writeToolSettings(next);
      return next;
    });
  }, []);

  return {
    tool,
    settings,
    current,
    active,
    loopRange: range,
    playSentence,
    step,
    toggleRepeat,
    setRate,
    stepRate,
    setShowText,
    setA: () => {
      dispatch({ type: "setA", sentences });
    },
    setB: () => {
      dispatch({ type: "setB", sentences });
    },
    clearLoop: () => {
      dispatch({ type: "clearLoop" });
    },
    seekBy: (direction: 1 | -1) => {
      player.seekBy(direction * SEEK_MS);
    },
  };
}
