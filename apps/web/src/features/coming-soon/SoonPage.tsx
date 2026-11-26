import { Badge, Button, EmptyState } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import { Page } from "../../app/Page";
import type { MenuLabelKey } from "../../app/nav-config";

export function SoonPage({ titleKey }: { titleKey: MenuLabelKey }) {
  const { t } = useTranslation("app");
  const navigate = useNavigate();
  return (
    <Page title={t(titleKey)}>
      <p>
        <Badge>{t("soon.badge")}</Badge>
      </p>
      <EmptyState
        message={t("soon.message")}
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
