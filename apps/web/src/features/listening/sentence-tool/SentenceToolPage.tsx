import { EmptyState } from "@learn-ielts/ui";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import type { SectionTranscript } from "../../../api/learning";
import { useSettings } from "../../../app/settings";
import { useSegmentPlayer } from "../player/use-segment-player";
import { useToolKeys } from "../player/use-listening-keys";
import { shadowingPath } from "../routes";
import { TranscriptGate } from "../transcript/TranscriptGate";
import { useSectionTranscript } from "../transcript/use-section-transcript";
import { ControlPanel } from "./ControlPanel";
import { KeyHelpDialog } from "./KeyHelpDialog";
import { useLessonPhrases } from "./SavePhrase";
import { SentenceList } from "./SentenceList";
import { neighbour, orderSentences } from "./sentence-state";
import { RATES } from "./tool-settings";
import { useSentenceTool } from "./use-sentence-tool";
import "./sentence-tool.css";

function Tool({ sectionId, transcript }: { sectionId: string; transcript: SectionTranscript }) {
  const { t } = useTranslation("listening");
  const { language, shortcuts } = useSettings();
  const { refetch } = useSectionTranscript(sectionId);
  const links = useMemo(
    () => transcript.audio.map((link) => ({ part: link.part, url: link.url })),
    [transcript],
  );
  const { player, state } = useSegmentPlayer({
    links,
    refetchLinks: async () =>
      (await refetch()).data?.audio.map((link) => ({ part: link.part, url: link.url })),
  });
  const sentences = useMemo(() => orderSentences(transcript.sentences), [transcript]);
  const tool = useSentenceTool(sentences, player, state);
  const phrases = useLessonPhrases(sectionId, sentences);
  const [help, setHelp] = useState(false);
  const [showTranslation, setShowTranslation] = useState(false);

  const hasTranslation = sentences.some((sentence) => sentence.translation !== undefined);
  const hasDoubtful = sentences.some((sentence) =>
    sentence.words?.some((word) => word.low_confidence),
  );

  useToolKeys(shortcuts, (key) => {
    switch (key) {
      case "toggle":
        void player.toggle();
        break;
      case "back":
        tool.seekBy(-1);
        break;
      case "forward":
        tool.seekBy(1);
        break;
      case "previous":
        tool.step(-1);
        break;
      case "next":
        tool.step(1);
        break;
      case "repeat":
        tool.toggleRepeat();
        break;
      case "setA":
        tool.setA();
        break;
      case "setB":
        tool.setB();
        break;
      case "slower":
        tool.stepRate(RATES, -1);
        break;
      case "faster":
        tool.stepRate(RATES, 1);
        break;
      case "help":
        setHelp(true);
        break;
    }
  });

  if (sentences.length === 0) {
    return <EmptyState message={t("tool.empty")} />;
  }
  const currentId = tool.tool.currentId;
  return (
    <div className="tool">
      <p>{t("tool.lead")}</p>
      <ControlPanel
        playing={state.playing}
        hasCurrent={tool.current !== undefined}
        hasPrevious={neighbour(sentences, currentId, -1) !== undefined}
        hasNext={neighbour(sentences, currentId, 1) !== undefined}
        repeat={tool.tool.repeat}
        rate={state.rate}
        showText={tool.settings.showText}
        hasTranslation={hasTranslation}
        showTranslation={showTranslation}
        aSet={tool.tool.aId !== null}
        bSet={tool.tool.bId !== null}
        looping={tool.loopRange !== null}
        problem={tool.tool.problem}
        onToggle={() => {
          void player.toggle();
        }}
        onPrevious={() => {
          tool.step(-1);
        }}
        onNext={() => {
          tool.step(1);
        }}
        onRepeat={tool.toggleRepeat}
        onRate={tool.setRate}
        onSetA={tool.setA}
        onSetB={tool.setB}
        onClearLoop={tool.clearLoop}
        onShowText={tool.setShowText}
        onShowTranslation={setShowTranslation}
        onHelp={() => {
          setHelp(true);
        }}
      />
      {tool.settings.showText && hasDoubtful ? (
        <p className="tool-legend">
          <span className="tool-word--doubtful">{t("tool.legendSample")}</span> {t("tool.legend")}
        </p>
      ) : null}
      {state.error ? <p role="alert">{t("tool.audioError")}</p> : null}
      <SentenceList
        sentences={sentences}
        activeId={tool.active}
        showText={tool.settings.showText}
        language={showTranslation && hasTranslation ? language : null}
        onPlay={tool.playSentence}
        {...(tool.settings.showText ? { below: phrases.below } : {})}
      />
      {tool.settings.showText && phrases.credit !== null ? (
        <p className="vocab-muted">{phrases.credit}</p>
      ) : null}
      <p>
        <Link to={shadowingPath(sectionId, currentId ?? undefined)}>{t("tool.toShadowing")}</Link>
      </p>
      <KeyHelpDialog open={help} onOpenChange={setHelp} />
    </div>
  );
}

export function SentenceToolPage() {
  const { t } = useTranslation("listening");
  const { sectionId = "" } = useParams();
  const transcript = useSectionTranscript(sectionId);
  return (
    <TranscriptGate title={t("tool.title")} transcript={transcript}>
      {(data) => <Tool sectionId={sectionId} transcript={data} />}
    </TranscriptGate>
  );
}
