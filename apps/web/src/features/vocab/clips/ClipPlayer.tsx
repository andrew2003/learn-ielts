import { Button, Icon } from "@learn-ielts/ui";
import { useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { WordClip } from "../../../api/vocabulary";
import { useSegmentPlayer } from "../../listening/player/use-segment-player";

export const SLOW_RATE = 0.75;

export interface ClipPlayerProps {
  clip: WordClip;
  slow: boolean;
  repeat: boolean;
  /** Play as soon as the clip is shown: the learner had already pressed Play. */
  autoPlay: boolean;
  onSlow: () => void;
  onRepeat: () => void;
  onAnother: () => void;
  onPlayed: () => void;
  /** The audio cannot be played or its link is too old. */
  onFail: () => void;
}

/** The player of one clip; taking it off the screen stops the sound. */
export function ClipPlayer({
  clip,
  slow,
  repeat,
  autoPlay,
  onSlow,
  onRepeat,
  onAnother,
  onPlayed,
  onFail,
}: ClipPlayerProps) {
  const { t } = useTranslation("vocab");
  const links = useMemo(() => [{ part: 1, url: clip.audio_url }], [clip.audio_url]);
  const { player, state } = useSegmentPlayer({ links });
  const events = useRef({ onPlayed, onFail });
  events.current = { onPlayed, onFail };

  useEffect(() => {
    player.setRate(slow ? SLOW_RATE : 1);
  }, [player, slow]);
  useEffect(() => {
    if (state.ended) {
      events.current.onPlayed();
    }
  }, [state.ended]);
  useEffect(() => {
    if (state.error) {
      events.current.onFail();
    }
  }, [state.error]);

  const play = () => {
    if (Date.parse(clip.expires_at) <= Date.now()) {
      events.current.onFail();
      return;
    }
    void player.playSegment(
      { part: 1, startMs: clip.start_ms, endMs: clip.end_ms },
      { loop: repeat },
    );
  };
  const playRef = useRef(play);
  playRef.current = play;
  const auto = useRef(autoPlay);
  useEffect(() => {
    if (auto.current) {
      playRef.current();
    }
  }, []);

  const toggleRepeat = () => {
    if (repeat) {
      player.clearLoop(clip.end_ms);
    } else if (state.playing) {
      player.setLoop(clip.start_ms, clip.end_ms);
    }
    onRepeat();
  };

  return (
    <div className="vocab-row">
      <Button variant="secondary" onClick={play}>
        <Icon name="play" /> {t("heard.play")}
      </Button>
      <Button variant="secondary" onClick={onAnother}>
        {t("heard.another")}
      </Button>
      <Button variant="secondary" aria-pressed={slow} onClick={onSlow}>
        {t("heard.slow")}
      </Button>
      <Button variant="secondary" aria-pressed={repeat} onClick={toggleRepeat}>
        {t("heard.repeat")}
      </Button>
    </div>
  );
}
