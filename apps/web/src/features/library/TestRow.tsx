import { Badge } from "@learn-ielts/ui";
import type { BadgeTone } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type { TestSummary } from "../../api/content";

const SOURCES = ["official", "practice", "user_upload", "ai_made"];
const TRUSTS = ["official", "recalled", "unverified"];
const LABELS = ["private", "contribute", "incomplete", "ai_answers", "needs_check"];
const SKILLS = ["listening", "reading", "writing", "speaking"];

const LABEL_TONE: Record<string, BadgeTone> = {
  incomplete: "warning",
  needs_check: "warning",
  ai_answers: "ai",
};

export function useBadgeTexts() {
  const { t } = useTranslation("library");
  return {
    source: (value: string) => t(`source.${SOURCES.includes(value) ? value : "other"}`),
    trust: (value: string) => t(`trust.${TRUSTS.includes(value) ? value : "other"}`),
    label: (value: string) => t(`label.${LABELS.includes(value) ? value : "other"}`),
    skill: (value: string) => t(`skill.${SKILLS.includes(value) ? value : "other"}`),
  };
}

export function TestBadges({
  source,
  trust,
  skills,
  labels,
}: {
  source: string;
  trust: string;
  skills: readonly string[];
  labels: readonly string[];
}) {
  const text = useBadgeTexts();
  return (
    <p className="library-badges">
      <Badge tone={source === "ai_made" ? "ai" : "neutral"}>{text.source(source)}</Badge>
      <Badge>{text.trust(trust)}</Badge>
      {skills.map((skill) => (
        <Badge key={skill} tone="primary">
          {text.skill(skill)}
        </Badge>
      ))}
      {labels.map((label) => (
        <Badge key={label} tone={LABEL_TONE[label] ?? "neutral"}>
          {text.label(label)}
        </Badge>
      ))}
    </p>
  );
}

export function TestRow({ test }: { test: TestSummary }) {
  return (
    <li className="library-row">
      <Link to={`/library/tests/${test.id}`} className="library-row__title">
        {test.title}
      </Link>
      <TestBadges
        source={test.source}
        trust={test.trust}
        skills={test.skills}
        labels={test.labels}
      />
    </li>
  );
}
