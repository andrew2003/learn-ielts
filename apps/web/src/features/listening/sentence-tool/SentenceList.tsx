import { VisuallyHidden } from "@learn-ielts/ui";
import { memo, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { TranscriptSentence } from "../../../api/learning";

export type TranslationLanguage = "vi" | "en";

export function translationOf(
  sentence: TranscriptSentence,
  language: TranslationLanguage,
): string | undefined {
  const other = language === "vi" ? "en" : "vi";
  return sentence.translation?.[language] ?? sentence.translation?.[other];
}

interface RowProps {
  sentence: TranscriptSentence;
  number: number;
  active: boolean;
  showText: boolean;
  translation: string | undefined;
  onPlay: (sentence: TranscriptSentence) => void;
}

const Row = memo(function Row({
  sentence,
  number,
  active,
  showText,
  translation,
  onPlay,
}: RowProps) {
  const { t } = useTranslation("listening");
  const item = useRef<HTMLLIElement>(null);
  useEffect(() => {
    const element = item.current;
    if (active && element !== null && typeof element.scrollIntoView === "function") {
      element.scrollIntoView({ block: "nearest" });
    }
  }, [active]);
  const words = sentence.words;
  return (
    <li ref={item} className={active ? "tool-row tool-row--active" : "tool-row"}>
      <button
        type="button"
        className="tool-sentence"
        aria-current={active ? "true" : undefined}
        onClick={() => {
          onPlay(sentence);
        }}
      >
        <span className="tool-sentence__marker" aria-hidden="true">
          {active ? "▶" : number}
        </span>
        <span className="tool-sentence__body">
          {showText ? (
            <span className="tool-sentence__text">
              {words !== undefined && words.length > 0
                ? words.map((word, at) => (
                    <span key={`${String(at)}-${word.text}`}>
                      {at > 0 ? " " : ""}
                      {word.low_confidence ? (
                        <span className="tool-word--doubtful">
                          {word.text}
                          <VisuallyHidden>{t("tool.doubtfulWord")}</VisuallyHidden>
                        </span>
                      ) : (
                        word.text
                      )}
                    </span>
                  ))
                : sentence.text}
            </span>
          ) : (
            <>
              <span className="tool-bar" aria-hidden="true" />
              <VisuallyHidden>{t("tool.hiddenSentence", { n: number })}</VisuallyHidden>
            </>
          )}
          {active ? <VisuallyHidden>{t("tool.nowPlaying")}</VisuallyHidden> : null}
        </span>
      </button>
      {translation !== undefined ? <p className="tool-translation">{translation}</p> : null}
    </li>
  );
});

export interface SentenceListProps {
  sentences: readonly TranscriptSentence[];
  activeId: string | null;
  showText: boolean;
  language: TranslationLanguage | null;
  onPlay: (sentence: TranscriptSentence) => void;
}

export function SentenceList({
  sentences,
  activeId,
  showText,
  language,
  onPlay,
}: SentenceListProps) {
  const { t } = useTranslation("listening");
  const parts = [...new Set(sentences.map((sentence) => sentence.part))];
  return (
    <div className="tool-parts">
      {parts.map((part) => (
        <section key={part} aria-labelledby={`tool-part-${String(part)}`}>
          <h2 id={`tool-part-${String(part)}`}>{t("tool.partHeading", { part })}</h2>
          <ul className="tool-list">
            {sentences
              .filter((sentence) => sentence.part === part)
              .map((sentence) => (
                <Row
                  key={sentence.id}
                  sentence={sentence}
                  number={sentences.indexOf(sentence) + 1}
                  active={sentence.id === activeId}
                  showText={showText}
                  translation={language === null ? undefined : translationOf(sentence, language)}
                  onPlay={onPlay}
                />
              ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
