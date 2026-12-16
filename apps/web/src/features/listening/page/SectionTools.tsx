import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { dictationPath, sentenceToolPath, shadowingPath } from "../routes";

export interface SectionToolsProps {
  sectionId: string;
  title: string;
  /** Names the links when the same section has them twice on one screen. */
  label?: string;
}

/** The three learning tools of one section. */
export function SectionTools({ sectionId, title, label }: SectionToolsProps) {
  const { t } = useTranslation("listening");
  return (
    <nav aria-label={label ?? t("page.tools", { title })} className="listening-links">
      <Link to={sentenceToolPath(sectionId)}>{t("page.toSentence")}</Link>
      <Link to={dictationPath(sectionId)}>{t("page.toDictation")}</Link>
      <Link to={shadowingPath(sectionId)}>{t("page.toShadowing")}</Link>
    </nav>
  );
}
