import { useCallback, useEffect, useRef, useState } from "react";

import { audioEnv } from "../import/review/audio-env";
import type { AudioLike } from "../import/review/audio-env";

/**
 * One word's sound. `failed` means the file cannot be played at all; `blocked` means the browser
 * wants the learner to press play first.
 */
export function useWordAudio(url: string | null, autoPlay: boolean, onPlaying?: () => void) {
  const element = useRef<AudioLike | null>(null);
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  const [blocked, setBlocked] = useState(false);
  const playing = useRef(onPlaying);
  playing.current = onPlaying;

  const play = useCallback(() => {
    const audio = element.current;
    if (audio === null) {
      return;
    }
    audio.currentTime = 0;
    audio.play().then(
      () => {
        if (element.current === audio) {
          setBlocked(false);
          playing.current?.();
        }
      },
      (error: unknown) => {
        if (error instanceof Error && error.name === "NotSupportedError") {
          setFailedUrl(audio.src);
        }
        if (error instanceof Error && error.name === "NotAllowedError") {
          setBlocked(true);
        }
      },
    );
  }, []);

  useEffect(() => {
    if (url === null) {
      return undefined;
    }
    const audio = audioEnv.createAudio();
    const onError = () => {
      setFailedUrl(url);
    };
    audio.addEventListener("error", onError);
    audio.src = url;
    element.current = audio;
    if (autoPlay) {
      play();
    }
    return () => {
      audio.removeEventListener("error", onError);
      audio.pause();
      element.current = null;
    };
  }, [url, autoPlay, play]);

  return { play, blocked, failed: url !== null && failedUrl === url };
}
