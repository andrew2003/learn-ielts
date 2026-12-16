import { Badge, CheckboxField } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { SectionGroup } from "../../../api/content";
import { QUESTION_TYPES } from "./filters";
import { GroupPracticeStart } from "./GroupPracticeStart";

export interface SectionGroupsProps {
  sectionId: string;
  title: string;
  groups: readonly SectionGroup[];
}

/** The question groups that match the filters, each with a tick, and the button to practise them. */
export function SectionGroups({ sectionId, title, groups }: SectionGroupsProps) {
  const { t } = useTranslation("listening");
  const [ticked, setTicked] = useState<number[]>([]);
  const typeText = (group: SectionGroup): string => {
    if (group.question_type === null) {
      return t("practice.noType");
    }
    const value = group.question_type.value;
    return (QUESTION_TYPES as readonly string[]).includes(value)
      ? t(`practice.type.${value}`)
      : t("practice.typeOther");
  };
  const positions = groups
    .map((group) => group.position)
    .filter((position) => ticked.includes(position));
  if (groups.length === 0) {
    return null;
  }
  return (
    <>
      <ul className="listening-groups" aria-label={t("practice.groupsOf", { title })}>
        {groups.map((group) => (
          <li key={group.position}>
            <CheckboxField
              label={t("practice.group", {
                first: group.first_question,
                last: group.last_question,
                type: typeText(group),
              })}
              checked={ticked.includes(group.position)}
              onChange={(event) => {
                setTicked((current) =>
                  event.target.checked
                    ? [...current, group.position]
                    : current.filter((position) => position !== group.position),
                );
              }}
            />
            {group.question_type?.source === "ai" ? (
              <Badge tone="ai">{t("practice.aiLabelled")}</Badge>
            ) : null}
          </li>
        ))}
      </ul>
      <GroupPracticeStart sectionId={sectionId} positions={positions} />
    </>
  );
}
