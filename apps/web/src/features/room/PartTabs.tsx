import { Tabs } from "@learn-ielts/ui";
import { useState } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useMediaQuery } from "../import/review/use-media-query";

export const PHONE_QUERY = "(max-width: 599px)";

type TabName = "questions" | "instructions";

export interface PartTabsProps {
  instructions: ReactNode;
  questions: ReactNode;
  /** A new value brings the Questions tab back, so a focus request can reach its control. */
  focusNonce: number | null;
}

/** Below 600 px the instructions and the questions are two tabs; wider, two plain columns. */
export function PartTabs({ instructions, questions, focusNonce }: PartTabsProps) {
  const { t } = useTranslation("room");
  const phone = useMediaQuery(PHONE_QUERY, false);
  const [tab, setTab] = useState<TabName>("questions");

  const [seenNonce, setSeenNonce] = useState(focusNonce);
  // Set while rendering, so the Questions panel is already shown in the commit
  // where the parent's effect moves focus into it.
  if (focusNonce !== seenNonce) {
    setSeenNonce(focusNonce);
    if (focusNonce !== null) {
      setTab("questions");
    }
  }

  if (!phone) {
    return (
      <div className="room-part__body">
        <div className="room-part__instructions">{instructions}</div>
        <div className="room-part__questions-column">{questions}</div>
      </div>
    );
  }
  return (
    <Tabs
      label={t("tabs.label")}
      value={tab}
      onChange={setTab}
      tabs={[
        { value: "questions", label: t("tabs.questions"), panel: questions },
        { value: "instructions", label: t("tabs.instructions"), panel: instructions },
      ]}
    />
  );
}
