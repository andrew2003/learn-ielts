import { Button, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { useOutbox } from "./use-outbox";

export interface OutboxStatusProps {
  outbox: ReturnType<typeof useOutbox>;
  /** While cards are being rated the waiting line would come and go with every send. */
  quiet?: boolean;
}

export function OutboxStatus({ outbox, quiet = false }: OutboxStatusProps) {
  const { t } = useTranslation("vocab");
  const { waiting, notices, isVolatile, flush } = outbox;
  return (
    <>
      {quiet || waiting === 0 ? null : (
        <p role="status" className="vocab-row">
          {t("outbox.waiting", { count: waiting })}
          <Button variant="secondary" onClick={() => void flush()}>
            {t("outbox.retry")}
          </Button>
        </p>
      )}
      {notices.lost === 0 ? null : (
        <Notice kind="warning">{t("outbox.lost", { count: notices.lost })}</Notice>
      )}
      {notices.clock ? <Notice kind="warning">{t("outbox.clock")}</Notice> : null}
      {isVolatile ? <Notice kind="warning">{t("outbox.volatile")}</Notice> : null}
    </>
  );
}
