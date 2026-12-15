import { Badge, EmptyState } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import { Page } from "../../app/Page";

export function ListeningSoon({ name }: { name: "section" | "shadowing" }) {
  const { t } = useTranslation("listening");
  return (
    <Page title={t(`soon.${name}`)}>
      <p>
        <Badge>{t("soon.badge")}</Badge>
      </p>
      <EmptyState message={t("soon.message")} />
    </Page>
  );
}
