import { useCallback, useEffect, useRef, useState } from "react";

import { audioEnv } from "../import/review/audio-env";
import type { AudioLike } from "../import/review/audio-env";
import { isOfflineAudio, loadOfflineAudio } from "../offline/audio";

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
  // The address asked for; the player may hold a copy of a stored file instead.
  const asked = useRef(url);
  asked.current = url;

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
          setFailedUrl(asked.current);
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
    let stored: string | null = null;
    let left = false;
    const start = (source: string) => {
      audio.src = source;
      element.current = audio;
      if (autoPlay) {
        play();
      }
    };
    if (isOfflineAudio(url)) {
      void loadOfflineAudio(url).then((source) => {
        if (source === null) {
          onError();
        } else if (left) {
          URL.revokeObjectURL(source);
        } else {
          stored = source;
          start(source);
        }
      });
    } else {
      start(url);
    }
    return () => {
      left = true;
      audio.removeEventListener("error", onError);
      audio.pause();
      element.current = null;
      if (stored !== null) {
        URL.revokeObjectURL(stored);
      }
    };
  }, [url, autoPlay, play]);

  return { play, blocked, failed: url !== null && failedUrl === url };
}
