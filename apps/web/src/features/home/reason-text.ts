import type { TFunction } from "i18next";

import type { LearningComponents } from "@learn-ielts/api";

import { SKILLS, typeKey } from "../errors/pattern-text";

type PlanReason = LearningComponents["schemas"]["PlanReason"];

const PLAIN = [
  "NEXT_TOPIC",
  "SKILL_NOT_SEEN",
  "LIGHT_AFTER_BREAK",
  "ADDED_BY_YOU",
  "EXAM_SOON",
  "NEXT_PART",
];

/** The reason of a proposal as a sentence; an unknown code or a missing value stays neutral. */
export function dailyReason(t: TFunction<"home">, reason: PlanReason): string {
  const { count, days, error_code: error, skill } = reason.params;
  if (reason.code === "REVIEW_DUE" && count !== undefined) {
    return t("reason.REVIEW_DUE", { count });
  }
  if (reason.code === "REPEATED_ERROR" && count !== undefined && days !== undefined) {
    if (error === undefined) {
      return t("reason.REPEATED_ERROR_UNNAMED", { count, days });
    }
    const key = typeKey(error);
    return t("reason.REPEATED_ERROR", {
      count,
      days,
      error: key === "other" ? error : t(`errors:${key}`),
    });
  }
  if (reason.code === "WEAK_SKILL" && skill !== undefined && SKILLS.includes(skill)) {
    return t("reason.WEAK_SKILL", { skill: t(`skill.${skill}`) });
  }
  return PLAIN.includes(reason.code) ? t(`reason.${reason.code}`) : t("reason.UNKNOWN");
}
