import { useEffect, useState } from "react";

import { audioEnv } from "./audio-env";
import { loadPeaks } from "./peaks";
import type { PeakResult, Peaks } from "./peaks";

export interface WaveTrack {
  startMs: number;
  endMs: number;
  peaks: Peaks;
}

export type WaveState =
  | { kind: "loading" }
  | { kind: "ready"; tracks: WaveTrack[] }
  | { kind: "too_long" }
  | { kind: "unavailable" };

export interface PeakFile {
  fileId: string;
  startMs: number;
  endMs: number;
  url: string | undefined;
}

/** Waveform data of the files of a part, loaded once each. */
export function usePeaks(files: readonly PeakFile[]): WaveState {
  const [results, setResults] = useState<ReadonlyMap<string, PeakResult>>(new Map());
  const wanted = files.map((file) => `${file.fileId}|${file.url ?? ""}`).join(",");

  useEffect(() => {
    const control = new AbortController();
    for (const file of files) {
      if (file.url === undefined || results.has(file.fileId)) {
        continue;
      }
      const { url, fileId } = file;
      void loadPeaks(
        fileId,
        url,
        { fetchAudio: audioEnv.fetchAudio, decode: audioEnv.decode },
        control.signal,
      ).then((result) => {
        if (!control.signal.aborted) {
          setResults((current) => new Map(current).set(fileId, result));
        }
      });
    }
    return () => {
      control.abort();
    };
    // The files are summed up by `wanted`; `results` only gates what is still to load.
  }, [wanted]);

  const known = files.map((file) => results.get(file.fileId));
  if (known.some((result) => result?.status === "too_long")) {
    return { kind: "too_long" };
  }
  if (known.some((result) => result?.status === "unavailable")) {
    return { kind: "unavailable" };
  }
  const tracks: WaveTrack[] = [];
  for (const [index, result] of known.entries()) {
    const file = files[index];
    if (result?.status !== "ok" || file === undefined) {
      return { kind: "loading" };
    }
    tracks.push({ startMs: file.startMs, endMs: file.endMs, peaks: result.peaks });
  }
  return tracks.length === 0 ? { kind: "loading" } : { kind: "ready", tracks };
}
