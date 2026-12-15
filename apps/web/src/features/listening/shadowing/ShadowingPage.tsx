import { Button, EmptyState, Notice, SelectField } from "@learn-ielts/ui";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams, useSearchParams } from "react-router";

import type { SectionTranscript } from "../../../api/learning";
import { useSegmentPlayer } from "../player/use-segment-player";
import { orderSentences } from "../sentence-tool/sentence-state";
import { RATES } from "../sentence-tool/tool-settings";
import { sentenceToolPath } from "../routes";
import { TranscriptGate } from "../transcript/TranscriptGate";
import { useSectionTranscript } from "../transcript/use-section-transcript";
import { MicGuide } from "./MicGuide";
import type { MicProblem } from "./MicGuide";
import { TakeList } from "./TakeList";
import { addTake } from "./takes";
import type { Take } from "./takes";
import { useCompare } from "./use-compare";
import { useRecorder } from "./use-recorder";
import "./shadowing.css";

const PROBLEMS: readonly string[] = ["denied", "no_device", "busy", "unsupported", "insecure"];

function clock(ms: number): string {
  const seconds = Math.floor(ms / 1000);
  return `${String(Math.floor(seconds / 60))}:${String(seconds % 60).padStart(2, "0")}`;
}

function Shadow({ sectionId, transcript }: { sectionId: string; transcript: SectionTranscript }) {
  const { t } = useTranslation("listening");
  const [params, setParams] = useSearchParams();
  const { refetch } = useSectionTranscript(sectionId);
  const links = useMemo(
    () => transcript.audio.map((link) => ({ part: link.part, url: link.url })),
    [transcript],
  );
  const { player } = useSegmentPlayer({
    links,
    refetchLinks: async () =>
      (await refetch()).data?.audio.map((link) => ({ part: link.part, url: link.url })),
  });
  const sentences = useMemo(() => orderSentences(transcript.sentences), [transcript]);
  const selectedId = params.get("sentence");
  const sentence = sentences.find((item) => item.id === selectedId);
  const model = useMemo(
    () =>
      sentence === undefined
        ? undefined
        : { part: sentence.part, startMs: sentence.start_ms, endMs: sentence.end_ms },
    [sentence],
  );
  const compare = useCompare(player, model);
  const [takes, setTakes] = useState<Record<string, Take[]>>({});
  const all = useRef(takes);
  all.current = takes;
  const nextId = useRef(1);
  const recordingFor = useRef<string | null>(null);
  const [rate, setRate] = useState(1);
  const [everRecorded, setEverRecorded] = useState(false);

  useEffect(
    () => () => {
      for (const list of Object.values(all.current)) {
        for (const take of list) {
          URL.revokeObjectURL(take.url);
        }
      }
    },
    [],
  );

  const recorder = useRecorder(
    useCallback(({ blob, durationMs }) => {
      const key = recordingFor.current;
      if (key === null) {
        return;
      }
      const take: Take = { id: nextId.current++, url: URL.createObjectURL(blob), durationMs };
      setEverRecorded(true);
      setTakes((old) => {
        const { kept, dropped } = addTake(old[key] ?? [], take);
        for (const gone of dropped) {
          URL.revokeObjectURL(gone.url);
        }
        return { ...old, [key]: kept };
      });
    }, []),
  );

  const choose = (id: string) => {
    compare.stop();
    recorder.reset();
    setParams({ sentence: id }, { replace: true });
  };

  const mine = selectedId === null ? [] : (takes[selectedId] ?? []);
  const problem = PROBLEMS.includes(recorder.kind) ? (recorder.kind as MicProblem) : null;
  const recording = recorder.kind === "recording";

  const remove = (take: Take) => {
    URL.revokeObjectURL(take.url);
    compare.stop();
    setTakes((old) => ({
      ...old,
      [selectedId ?? ""]: (old[selectedId ?? ""] ?? []).filter((item) => item.id !== take.id),
    }));
  };

  if (sentences.length === 0) {
    return <EmptyState message={t("shadow.empty")} />;
  }
  return (
    <div className="shadow">
      <p>{t("shadow.lead")}</p>
      <Notice kind="info">{t("shadow.privacy")}</Notice>
      <p>{t("shadow.noScore")}</p>
      <section aria-labelledby="shadow-pick">
        <h2 id="shadow-pick">{t("shadow.pick")}</h2>
        <ul className="shadow-sentences">
          {sentences.map((item) => (
            <li key={item.id}>
              <Button
                variant="secondary"
                className="shadow-sentence-button"
                aria-pressed={item.id === selectedId}
                onClick={() => {
                  choose(item.id);
                }}
              >
                {item.text}
              </Button>
            </li>
          ))}
        </ul>
      </section>
      {sentence === undefined ? null : (
        <ol className="shadow-steps">
          <li className="shadow-step">
            <h2>{t("shadow.step1")}</h2>
            <p>{sentence.text}</p>
            <div className="shadow-row">
              <Button
                disabled={recording}
                onClick={() => {
                  compare.playModel();
                }}
              >
                {t("shadow.playModel")}
              </Button>
              <SelectField
                label={t("shadow.speed")}
                value={String(rate)}
                onChange={(event) => {
                  const next = Number(event.target.value);
                  setRate(next);
                  player.setRate(next);
                }}
              >
                {RATES.map((value) => (
                  <option key={value} value={String(value)}>
                    {t("tool.rate", { rate: value })}
                  </option>
                ))}
              </SelectField>
            </div>
          </li>
          <li className="shadow-step">
            <h2>{t("shadow.step2")}</h2>
            {everRecorded ? null : <p>{t("shadow.headphones")}</p>}
            {problem === null ? (
              <div className="shadow-row">
                {recording ? (
                  <>
                    <Button onClick={recorder.stop}>{t("shadow.stop")}</Button>
                    <meter
                      className="shadow-meter"
                      min={0}
                      max={1}
                      value={recorder.level}
                      aria-label={t("shadow.level")}
                    />
                    <span role="timer" aria-label={t("shadow.elapsed")}>
                      {clock(recorder.elapsedMs)}
                    </span>
                  </>
                ) : (
                  <Button
                    loading={recorder.kind === "asking"}
                    onClick={() => {
                      compare.stop();
                      recordingFor.current = selectedId;
                      void recorder.start();
                    }}
                  >
                    {mine.length > 0 ? t("shadow.recordAgain") : t("shadow.record")}
                  </Button>
                )}
              </div>
            ) : (
              <MicGuide
                problem={problem}
                sectionId={sectionId}
                onRetry={() => {
                  recordingFor.current = selectedId;
                  void recorder.start();
                }}
              />
            )}
          </li>
          <li className="shadow-step">
            <h2>{t("shadow.step3")}</h2>
            {mine.length === 0 ? (
              <p>{t("shadow.noTakes")}</p>
            ) : (
              <>
                <TakeList
                  takes={mine}
                  mode={compare.mode}
                  onPlay={(take) => {
                    compare.playTake(take.url);
                  }}
                  onBoth={(take) => {
                    compare.playModel(take.url);
                  }}
                  onRemove={remove}
                />
                {compare.mode === "idle" ? null : (
                  <Button variant="secondary" onClick={compare.stop}>
                    {t("shadow.stopPlaying")}
                  </Button>
                )}
              </>
            )}
          </li>
        </ol>
      )}
      <p>
        <Link to={sentenceToolPath(sectionId)}>{t("shadow.toTool")}</Link>
      </p>
    </div>
  );
}

export function ShadowingPage() {
  const { t } = useTranslation("listening");
  const { sectionId = "" } = useParams();
  const transcript = useSectionTranscript(sectionId);
  return (
    <TranscriptGate title={t("shadow.title")} transcript={transcript}>
      {(data) => <Shadow sectionId={sectionId} transcript={data} />}
    </TranscriptGate>
  );
}
