import { Button, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { Finish } from "./use-finish";

export type FinishBlock = "unsaved" | "offline" | "empty";

export interface FinishBarProps {
  count: number;
  block: FinishBlock | null;
  finish: Pick<Finish, "notice" | "open">;
}

export function FinishBar({ count, block, finish }: FinishBarProps) {
  const { t } = useTranslation("import-review");
  return (
    <section className="review-finish" aria-label={t("finish.region")}>
      <div className="review-finish__row">
        <p className="review-finish__count">{t("finish.count", { count })}</p>
        <Button disabled={block !== null} onClick={finish.open}>
          {t("finish.button")}
        </Button>
      </div>
      {block === null ? null : (
        <p className="review-finish__reason" role="status">
          {t(`finish.block.${block}`)}
        </p>
      )}
      {finish.notice === null ? null : (
        <Notice kind={finish.notice === "NOT_READY" ? "info" : "error"}>
          <p role="alert">{t(`finish.notice.${finish.notice}`)}</p>
        </Notice>
      )}
    </section>
  );
}
