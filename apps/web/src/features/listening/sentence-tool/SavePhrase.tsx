import { Button } from "@learn-ielts/ui";
import { useCallback, useEffect, useMemo, useRef } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { CollocationSuggestion } from "../../../api/collocations";
import type { TranscriptSentence } from "../../../api/learning";
import { suggestionKey, useSuggestions } from "../../collocations/use-suggestions";
import { isLocked } from "../../vocab/query";
import "../../vocab/vocab.css";

interface SavePhraseProps {
  open: CollocationSuggestion[];
  done: string[];
  saving: string | null;
  failed: string | null;
  save: (item: CollocationSuggestion) => Promise<void>;
}

/** The save buttons of the phrases suggested from one sentence. */
function SavePhrase({ open, done, saving, failed, save }: SavePhraseProps) {
  const { t } = useTranslation("collocations");
  const newest = useRef<HTMLParagraphElement>(null);
  const shown = useRef(done.length);
  // A button that held the focus is gone; what was saved before this appeared takes nothing.
  useEffect(() => {
    if (done.length > shown.current) {
      newest.current?.focus();
    }
    shown.current = done.length;
  }, [done.length]);
  return (
    <>
      {done.map((key, at) => (
        <p
          key={key}
          {...(at === done.length - 1 ? { ref: newest } : {})}
          tabIndex={-1}
          role="status"
        >
          {t("lessons.saved")}
        </p>
      ))}
      {open.map((item) => {
        const key = suggestionKey(item);
        return (
          <div key={key} className="vocab-row">
            <Button variant="secondary" loading={saving === key} onClick={() => void save(item)}>
              {t("lessons.save", { phrase: item.phrase })}
            </Button>
            {failed === key ? <span role="alert">{t("lessons.saveFailed")}</span> : null}
          </div>
        );
      })}
    </>
  );
}

/**
 * What goes under the sentences of a section: `below` for the list, and the credit of the source
 * while any phrase is under one. Anything that goes wrong with the suggestions leaves both empty.
 */
export function useLessonPhrases(sectionId: string, sentences: readonly TranscriptSentence[]) {
  const { query, save, saved, saving, failed } = useSuggestions();
  const data = query.data === undefined || isLocked(query.data) ? null : query.data;
  const rows = useMemo(() => {
    const found = new Map<string, ReactNode>();
    for (const sentence of sentences) {
      const here = (key: string) => key.startsWith(`${sectionId} ${sentence.id} `);
      const open = (data?.items ?? []).filter(
        (item) => here(suggestionKey(item)) && !saved.has(suggestionKey(item)),
      );
      const done = [...saved.keys()].filter(here);
      // Most sentences have nothing, and their rows stay as they were.
      if (open.length > 0 || done.length > 0) {
        found.set(
          sentence.id,
          <SavePhrase open={open} done={done} saving={saving} failed={failed} save={save} />,
        );
      }
    }
    return found;
  }, [sentences, sectionId, data, saved, saving, failed, save]);
  const below = useCallback(
    (sentence: TranscriptSentence) => rows.get(sentence.id) ?? null,
    [rows],
  );
  return { below, credit: rows.size > 0 ? (data?.attribution ?? null) : null };
}
