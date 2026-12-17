import type {
  CollocationPattern,
  CollocationRegister,
  CollocationSummary,
  L1Match,
} from "../../api/collocations";

export const PATTERNS: readonly CollocationPattern[] = [
  "verb_noun",
  "adj_noun",
  "noun_noun",
  "adv_adj",
  "verb_prep",
  "adj_or_noun_prep",
];
export const REGISTERS: readonly CollocationRegister[] = ["formal", "neutral", "informal"];
export const L1_MATCHES: readonly L1Match[] = ["same", "different", "unknown"];
export const STATES: readonly CollocationSummary["state"][] = ["active", "known", "suspended"];
export const MAX_VARIANTS = 5;
export const MAX_VARIANT_CHARS = 100;

export const lines = (text: string): string[] =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "");

/** "Not started" until the first step has been taken. */
export const stepKey = (step: CollocationSummary["step"]) =>
  step === "notice" ? ("step.notStarted" as const) : (`step.${step}` as const);
