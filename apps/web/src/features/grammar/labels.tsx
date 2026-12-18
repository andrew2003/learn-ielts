import { Badge } from "@learn-ielts/ui";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import type { ContentOrigin, MasteryLevel, PlanReason } from "../../api/grammar";

const KNOWN_REASONS = [
  "REVIEW_DUE",
  "REPEATED_ERROR",
  "NEXT_TOPIC",
  "WEAK_SKILL",
  "SKILL_NOT_SEEN",
  "LIGHT_AFTER_BREAK",
  "EXAM_SOON",
  "ADDED_BY_YOU",
  "GAP_TO_TARGET",
  "BELOW_BAND_4",
  "TARGET_FAR",
];

/** The reason as a sentence; a code this version does not know gets a neutral line. */
export function reasonText(t: TFunction, reason: PlanReason): string {
  if (!KNOWN_REASONS.includes(reason.code)) {
    return t("reason.UNKNOWN");
  }
  return t(`reason.${reason.code}`, {
    count: reason.params.count ?? 0,
    days: reason.params.days ?? 0,
    error_code: reason.params.error_code ?? "",
    topic_code: reason.params.topic_code ?? "",
  });
}

const TONES = {
  not_started: "neutral",
  learning: "warning",
  good_at_exercises: "primary",
  usable: "success",
} as const;

export function MasteryBadge({ level }: { level: MasteryLevel }) {
  const { t } = useTranslation("grammar");
  return <Badge tone={TONES[level]}>{t(`mastery.${level}`)}</Badge>;
}

/** The label of content written by a model; content checked by a teacher has none. */
export function OriginLabel({ origin }: { origin: ContentOrigin }) {
  const { t } = useTranslation("grammar");
  if (origin === "teacher_reviewed") {
    return null;
  }
  return <Badge tone="ai">{t(`origin.${origin}`)}</Badge>;
}
