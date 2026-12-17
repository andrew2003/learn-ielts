import type { ReactNode } from "react";

import { rangesInSentence } from "./phrase";

/** The sentence with the words of the phrase marked. */
export function Marked({ sentence, phrase }: { sentence: string; phrase: string | null }) {
  const ranges = phrase === null ? null : rangesInSentence(phrase, sentence);
  if (ranges === null) {
    return <p>{sentence}</p>;
  }
  const parts: ReactNode[] = [];
  let from = 0;
  for (const [start, end] of ranges) {
    parts.push(sentence.slice(from, start), <mark key={start}>{sentence.slice(start, end)}</mark>);
    from = end;
  }
  parts.push(sentence.slice(from));
  return <p>{parts}</p>;
}
