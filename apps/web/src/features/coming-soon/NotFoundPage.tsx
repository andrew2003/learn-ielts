import { EmptyState, Button } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import { Page } from "../../app/Page";

export function NotFoundPage() {
  const { t } = useTranslation("app");
  const navigate = useNavigate();
  return (
    <Page title={t("page.notFound")}>
      <EmptyState
        message={t("notFound.message")}
        action={
          <Button
            onClick={() => {
              void navigate("/");
            }}
          >
            {t("soon.backHome")}
          </Button>
        }
      />
    </Page>
  );
}
