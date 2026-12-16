import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { drillPath } from "../routes";
import { DRILL_KINDS } from "./extract";
import "./drills.css";

export function DrillsBlock() {
  const { t } = useTranslation("listening");
  return (
    <section className="listening-block" aria-labelledby="drills-title">
      <h2 id="drills-title">{t("drills.title")}</h2>
      <ul className="drill-links">
        {DRILL_KINDS.map((kind) => (
          <li key={kind}>
            <Link to={drillPath(kind)} className="drill-link">
              {t(`drills.kind.${kind}`)}
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}
