import { EmptyState } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

export function EmptyListening() {
  const { t } = useTranslation("listening");
  return (
    <EmptyState
      message={t("page.empty")}
      action={
        <Link to="/import" className="ui-button ui-button--primary">
          {t("page.import")}
        </Link>
      }
    />
  );
}
