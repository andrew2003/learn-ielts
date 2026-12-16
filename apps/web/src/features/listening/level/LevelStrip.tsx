import { Button, LoadingState, Notice } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { LevelDialog } from "./LevelDialog";
import { useLevel, usePlacement } from "./use-level";

export function LevelStrip() {
  const { t } = useTranslation("listening");
  const level = useLevel();
  const online = useOnlineStatus();
  const [open, setOpen] = useState(false);
  const [saved, setSaved] = useState<number | null>(null);
  const placement = usePlacement((next) => {
    setOpen(false);
    setSaved(next.level);
  });
  const retry = () => {
    void level.refetch();
  };
  const data = level.data;
  const isDefault = data?.reason === "DEFAULT_LEVEL";

  return (
    <section className="listening-block" aria-labelledby="level-title">
      <h2 id="level-title">{t("level.title")}</h2>
      {online || open ? null : <Notice kind="warning">{t("level.offline")}</Notice>}
      {data === undefined ? (
        level.isError ? (
          <QueryError error={level.error} onRetry={retry} />
        ) : (
          <LoadingState label={t("level.loading")} retryLabel={t("page.retry")} onRetry={retry} />
        )
      ) : (
        <>
          <p>{isDefault ? t("level.prompt") : t("level.yours", { level: data.level })}</p>
          <Button
            variant="secondary"
            onClick={() => {
              placement.reset();
              setSaved(null);
              setOpen(true);
            }}
          >
            {isDefault ? t("level.find") : t("level.redo")}
          </Button>
        </>
      )}
      <p role="status">{saved === null ? "" : t("level.saved", { level: saved })}</p>
      {open ? (
        <LevelDialog
          onClose={() => {
            setOpen(false);
          }}
          onPlace={(request) => {
            void placement.place(request);
          }}
          saving={placement.saving}
          error={placement.error}
        />
      ) : null}
    </section>
  );
}
