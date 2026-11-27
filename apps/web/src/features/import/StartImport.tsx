import { Button, Dialog, Notice, SegmentedControl } from "@learn-ielts/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "react-router";

import { useApi } from "../../api/context";
import { errorText } from "../../api/error-text";
import { ApiError, NetworkError } from "../../api/errors";
import { useSession } from "../../api/session";
import { uuidv7 } from "../../api/uuid";
import { QueryError } from "../../app/QueryError";
import { giveAiConsent, hasAiConsent } from "./consent";
import { DRAFTS_KEY } from "./DraftsList";
import type { QueueItem } from "./upload/queue";

type Kind = "test" | "book";
const LONG_PDF_PAGES = 80;
const BUSY = [
  "queued",
  "hashing",
  "starting",
  "uploading",
  "joining",
  "waiting_network",
  "rate_limited",
];

export interface StartImportProps {
  items: readonly QueueItem[];
}

export function StartImport({ items }: StartImportProps) {
  const { t } = useTranslation("import");
  const api = useApi();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const userId = useSession().data?.id ?? "";
  const [chosen, setChosen] = useState<Kind | null>(null);
  const [asking, setAsking] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const errorBox = useRef<HTMLDivElement>(null);
  const pending = useRef<{ body: string; key: string } | null>(null);

  const done = items.filter((item) => item.snapshot?.phase === "done");
  const failed = items.filter(
    (item) =>
      item.refusal !== null ||
      item.snapshot?.phase === "failed" ||
      item.snapshot?.phase === "cancelled",
  );
  const busy = items.some(
    (item) => item.refusal === null && BUSY.includes(item.snapshot?.phase ?? "queued"),
  );
  const longPdf = done.some((item) => (item.snapshot?.file?.pages ?? 0) > LONG_PDF_PAGES);
  const kind: Kind = chosen ?? (longPdf ? "book" : "test");

  const start = useMutation({
    mutationFn: async () => {
      const fileIds = done.flatMap((item) =>
        item.snapshot?.file ? [item.snapshot.file.file_id] : [],
      );
      const body = JSON.stringify({ kind, fileIds });
      if (pending.current?.body !== body) {
        pending.current = { body, key: uuidv7() };
      }
      return api.createImport({ kind, file_ids: fileIds }, pending.current.key);
    },
    onSuccess: (created) => {
      pending.current = null;
      void queryClient.invalidateQueries({ queryKey: DRAFTS_KEY });
      void navigate(`/import/${created.id}`);
    },
    onError: (error) => {
      if (!(error instanceof NetworkError)) {
        pending.current = null;
      }
    },
  });

  useEffect(() => {
    if (start.isError) {
      errorBox.current?.focus();
    }
  }, [start.isError]);

  const reason = busy ? t("start.reasonBusy") : done.length === 0 ? t("start.reasonNone") : null;

  const press = () => {
    if (hasAiConsent(localStorage, userId)) {
      start.mutate();
    } else {
      setAsking(true);
    }
  };

  const error = start.error;
  const duplicate = error instanceof ApiError && error.code === "DUPLICATE_IMPORT";
  const gone = error instanceof ApiError && error.status === 404;

  return (
    <section aria-labelledby="import-start">
      <h2 id="import-start">{t("start.title")}</h2>
      <SegmentedControl<Kind>
        label={t("start.kindLabel")}
        value={kind}
        onChange={setChosen}
        options={[
          { value: "test", label: t("start.kindTest") },
          { value: "book", label: t("start.kindBook") },
        ]}
      />
      <p>{t("start.summary", { ready: done.length, failed: failed.length })}</p>
      {failed.length > 0 ? <p>{t("start.failedLeftOut")}</p> : null}
      <Button
        ref={button}
        aria-disabled={reason !== null ? true : undefined}
        aria-describedby={reason !== null ? "import-start-reason" : undefined}
        loading={start.isPending}
        onClick={() => {
          if (reason === null) {
            press();
          }
        }}
      >
        {t("start.button")}
      </Button>
      {reason === null ? null : (
        <p id="import-start-reason" className="import-reason">
          {reason}
        </p>
      )}
      {start.isError ? (
        <div ref={errorBox} tabIndex={-1} className="import-error">
          {duplicate ? (
            <Notice kind="warning">
              <p role="alert">{t("start.duplicateTitle")}</p>
              {error.existingImportId === undefined ? null : (
                <Link to={`/import/${error.existingImportId}`}>{t("start.duplicateOpen")}</Link>
              )}
            </Notice>
          ) : gone ? (
            <Notice kind="error">
              <span role="alert">{t("start.fileGone")}</span>
            </Notice>
          ) : error instanceof ApiError && error.status < 500 ? (
            <Notice kind="error">
              <span role="alert">{errorText(t, error)}</span>
            </Notice>
          ) : (
            <QueryError
              error={error}
              onRetry={() => {
                start.mutate();
              }}
            />
          )}
        </div>
      ) : null}
      <Dialog
        open={asking}
        onOpenChange={(open) => {
          setAsking(open);
          if (!open) {
            window.setTimeout(() => button.current?.focus(), 0);
          }
        }}
        title={t("consent.title")}
        description={t("consent.what")}
        closeLabel={t("consent.close")}
        footer={
          <>
            <Button
              variant="secondary"
              onClick={() => {
                setAsking(false);
              }}
            >
              {t("consent.notNow")}
            </Button>
            <Button
              onClick={() => {
                giveAiConsent(localStorage, userId);
                setAsking(false);
                start.mutate();
              }}
            >
              {t("consent.agree")}
            </Button>
          </>
        }
      >
        <p>{t("consent.who")}</p>
        <p>{t("consent.keep")}</p>
      </Dialog>
    </section>
  );
}
