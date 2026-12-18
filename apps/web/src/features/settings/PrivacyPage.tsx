import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { Page } from "../../app/Page";
import "./settings.css";

const AI_FEATURES = ["grammarCheck", "wordFill", "transcriptTranslation", "lessonWriting"] as const;
const PRIVATE_BY_DEFAULT = ["files", "recordings", "vocabulary", "essays"] as const;

export function PrivacyPage() {
  const { t } = useTranslation("settings");
  return (
    <Page title={t("privacy.title")}>
      <div className="settings-stack">
        <section className="settings-section" aria-labelledby="privacy-private">
          <h2 id="privacy-private">{t("privacy.privateTitle")}</h2>
          <ul className="settings-list">
            {PRIVATE_BY_DEFAULT.map((key) => (
              <li key={key}>{t(`privacy.private.${key}`)}</li>
            ))}
          </ul>
        </section>
        <section className="settings-section" aria-labelledby="privacy-admin">
          <h2 id="privacy-admin">{t("privacy.adminTitle")}</h2>
          <p>{t("privacy.admin")}</p>
        </section>
        <section className="settings-section" aria-labelledby="privacy-ai">
          <h2 id="privacy-ai">{t("privacy.aiTitle")}</h2>
          <p>{t("privacy.ai")}</p>
          <ul className="settings-list">
            {AI_FEATURES.map((key) => (
              <li key={key}>{t(`privacy.aiFeature.${key}`)}</li>
            ))}
          </ul>
        </section>
        <section className="settings-section" aria-labelledby="privacy-delete">
          <h2 id="privacy-delete">{t("privacy.deleteTitle")}</h2>
          <p>{t("privacy.delete")}</p>
          <p>{t("privacy.export")}</p>
          <p>{t("privacy.email")}</p>
        </section>
        <p>
          <Link to="/settings">{t("privacy.back")}</Link>
        </p>
      </div>
    </Page>
  );
}
