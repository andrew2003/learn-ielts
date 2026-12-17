import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useState } from "react";

import type { CollocationSuggestion } from "../../api/collocations";
import { useApi } from "../../api/context";
import { intentKeys } from "../vocab/intent";
import { isExamError, isLocked, lockVocab, orLocked, vocabKeys } from "../vocab/query";
import { usePolled } from "../vocab/use-polled";

export interface SavedPhrase {
  id: string;
  phrase: string;
}

export const suggestionKey = (item: CollocationSuggestion): string =>
  `${item.source_ref.section_id} ${item.source_ref.sentence_id} ${item.phrase}`;

/** The phrases suggested from the learner's lessons, and saving one of them. */
export function useSuggestions() {
  const api = useApi();
  const queries = useQueryClient();
  const { query, gaveUp } = usePolled({
    queryKey: [...vocabKeys.all, "suggestions"],
    queryFn: () => orLocked(api.listCollocationSuggestions()),
    pending: (data) => !isLocked(data) && data.pending,
  });
  const [write] = useState(intentKeys);
  const [saved, setSaved] = useState<ReadonlyMap<string, SavedPhrase>>(new Map());
  const [failed, setFailed] = useState<string | null>(null);
  const [saving, setSaving] = useState<string | null>(null);

  const save = useCallback(
    async (item: CollocationSuggestion) => {
      const key = suggestionKey(item);
      const body = {
        phrase: item.phrase,
        pattern: item.pattern,
        meaning_vi: item.meaning_vi,
        l1_match: item.l1_match,
        example: item.evidence,
        source_kind: "listening" as const,
        section_id: item.source_ref.section_id,
      };
      setSaving(key);
      setFailed(null);
      try {
        const reply = await write(body, (id) => api.createCollocation(body, id));
        const phrase = "merged_into" in reply ? reply.collocation : reply;
        setSaved((current) => new Map(current).set(key, { id: phrase.id, phrase: phrase.phrase }));
        // The list and the suggestions both change; the server leaves out what is saved.
        void queries.invalidateQueries({ queryKey: vocabKeys.all });
      } catch (error) {
        if (isExamError(error)) {
          await lockVocab(queries);
        } else {
          setFailed(key);
        }
      } finally {
        setSaving(null);
      }
    },
    [api, queries, write],
  );

  return { query, gaveUp, save, saved, saving, failed };
}
