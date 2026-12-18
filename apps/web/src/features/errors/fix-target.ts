export type FixTarget =
  { kind: "tool"; path: string } | { kind: "soon"; path: string } | { kind: "note" };

const SENTENCE_TOOL_CAUSES = ["NOT_HEARD", "TOO_FAST", "NOT_IN_TIME", "TRAP"];

const SOON_PAGES: Record<string, string> = {
  PARAPHRASE: "/reading",
  TFNG_CONFUSION: "/reading",
  WRONG_LOCATION: "/reading",
  OFF_TOPIC: "/writing",
  COHERENCE: "/writing",
  PRONUNCIATION: "/speaking",
  HESITATION: "/speaking",
};

export const FALLBACK_TOOL_PATH = "/listening/learn";

/** Where "Fix now" leads for a cause; it only opens a tool and never changes a status. */
export function fixTarget(cause: string, sectionId: string | undefined): FixTarget {
  const section = sectionId === undefined ? null : encodeURIComponent(sectionId);
  if (SENTENCE_TOOL_CAUSES.includes(cause)) {
    return {
      kind: "tool",
      path: section === null ? FALLBACK_TOOL_PATH : `/listening/sections/${section}`,
    };
  }
  if (cause === "SPELLING") {
    return {
      kind: "tool",
      path: section === null ? FALLBACK_TOOL_PATH : `/listening/sections/${section}/dictation`,
    };
  }
  if (cause === "UNKNOWN_WORD") {
    return { kind: "tool", path: "/vocabulary" };
  }
  if (cause === "SENTENCE_STRUCTURE") {
    return { kind: "tool", path: "/grammar/topics" };
  }
  const soon = SOON_PAGES[cause];
  return soon === undefined ? { kind: "note" } : { kind: "soon", path: soon };
}
