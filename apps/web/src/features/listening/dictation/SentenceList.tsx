import { Button } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { TranscriptSentence } from "../../../api/learning";

export interface SentenceListProps {
  sentences: TranscriptSentence[];
  onSelect: (sentenceId: string) => void;
}

export function SentenceList({ sentences, onSelect }: SentenceListProps) {
  const { t } = useTranslation("listening");
  const parts = [...new Set(sentences.map((sentence) => sentence.part))].sort((a, b) => a - b);
  return (
    <div className="dictation-parts">
      {parts.map((part) => (
        <section key={part} aria-labelledby={`dictation-part-${String(part)}`}>
          <h2 id={`dictation-part-${String(part)}`}>{t("dictation.partHeading", { part })}</h2>
          <ul className="dictation-list">
            {sentences
              .filter((sentence) => sentence.part === part)
              .sort((a, b) => a.index - b.index)
              .map((sentence) => (
                <li key={sentence.id}>
                  <Button
                    variant="secondary"
                    className="dictation-sentence-button"
                    onClick={() => {
                      onSelect(sentence.id);
                    }}
                  >
                    {sentence.text}
                  </Button>
                </li>
              ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
