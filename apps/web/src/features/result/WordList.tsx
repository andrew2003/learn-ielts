import { Button } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { AttemptResult } from "../../api/practice";
import { LookupDialog } from "../vocab/LookupDialog";
import type { LookupRequest } from "../vocab/LookupDialog";
import { evidenceSentence } from "./evidence";

/** The words highlighted in the exam; nothing is looked up until the learner asks for one. */
export function WordList({ result, words }: { result: AttemptResult; words: readonly string[] }) {
  const { t } = useTranslation("result");
  const [request, setRequest] = useState<LookupRequest | null>(null);

  const add = (word: string) => {
    const sentence = evidenceSentence(result, word);
    setRequest({
      word,
      context:
        sentence === null
          ? undefined
          : { sentence, source_kind: "listening", attempt_id: result.attempt_id },
    });
  };

  return (
    <section aria-labelledby="result-words">
      <h2 id="result-words">{t("words")}</h2>
      <ul className="result-words">
        {words.map((word) => (
          <li key={word}>
            <span>{word}</span>{" "}
            <Button
              variant="secondary"
              onClick={() => {
                add(word);
              }}
            >
              {t("addWord", { word })}
            </Button>
          </li>
        ))}
      </ul>
      <LookupDialog
        request={request}
        onClose={() => {
          setRequest(null);
        }}
      />
    </section>
  );
}
