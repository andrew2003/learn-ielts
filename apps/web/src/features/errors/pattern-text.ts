import type { ErrorPatternSummary } from "../../api/learning";

export const LISTENING_TYPES = [
  "FORM_COMPLETION",
  "NOTE_COMPLETION",
  "TABLE_COMPLETION",
  "SENTENCE_COMPLETION",
  "MULTIPLE_CHOICE",
  "MULTIPLE_CHOICE_MANY",
  "MATCHING",
  "MAP_LABELLING",
  "DIAGRAM_LABELLING",
  "SHORT_ANSWER",
] as const;

export const KNOWN_CAUSES = [
  "CARELESS",
  "OTHER",
  "NEEDS_CHECK",
  "SPELLING",
  "TRAP",
  "UNKNOWN_WORD",
  "NOT_HEARD",
  "TOO_FAST",
  "NOT_IN_TIME",
  "TFNG_CONFUSION",
  "WRONG_LOCATION",
  "SENTENCE_STRUCTURE",
  "PARAPHRASE",
  "OFF_TOPIC",
  "COHERENCE",
  "PRONUNCIATION",
  "HESITATION",
] as const;

/** The causes a learner may pick for a Listening error. */
export const LISTENING_CAUSES = [
  "CARELESS",
  "OTHER",
  "SPELLING",
  "TRAP",
  "UNKNOWN_WORD",
  "NOT_HEARD",
  "TOO_FAST",
  "NOT_IN_TIME",
] as const;

export const KNOWN_REASONS = ["REPEATED", "RELAPSED", "WEAKEST_SKILL", "RECENT"] as const;
export const KNOWN_STATUSES = ["new", "fixing", "stable", "fixed", "relapsed"] as const;
export const KNOWN_EXCLUDED = [
  "DISPUTED",
  "AI_UNREVIEWED",
  "POOR_AUDIO",
  "REPORTED_WRONG",
  "INTERRUPTED_BLANK",
  "GUESSED",
  "REGRADED_CORRECT",
] as const;
export const SKILLS = ["listening", "reading", "writing", "speaking"] as const;

const has = (list: readonly string[], value: string): boolean => list.includes(value);

export const typeKey = (code: string): string =>
  has(LISTENING_TYPES, code) ? `pattern.code.${code}` : "other";
export const slugKey = (slug: string): string => typeKey(slug.toUpperCase());
export const causeKey = (cause: string): string =>
  has(KNOWN_CAUSES, cause) ? `cause.${cause}` : "other";
export const statusKey = (status: string): string =>
  has(KNOWN_STATUSES, status) ? `status.${status}` : "other";
export const excludedKey = (reason: string): string =>
  has(KNOWN_EXCLUDED, reason) ? `excluded.${reason}` : "other";
export const reasonKeys = (reasons: readonly string[]): string[] =>
  reasons.filter((reason) => has(KNOWN_REASONS, reason)).map((reason) => `reason.${reason}`);

export const CARELESS_ASK_AT = 3;

/** A Careless pattern that keeps coming back asks again; "Keep careless" waits for three more. */
export function shouldAskAboutCareless(
  pattern: Pick<ErrorPatternSummary, "cause" | "count_7d">,
  kept: number | undefined,
): boolean {
  if (pattern.cause !== "CARELESS" || pattern.count_7d < CARELESS_ASK_AT) {
    return false;
  }
  return kept === undefined || pattern.count_7d >= kept + CARELESS_ASK_AT;
}
