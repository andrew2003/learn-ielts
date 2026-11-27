import { Badge, Button, ProgressBar } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";

import { codeText } from "../../api/error-text";
import { formatBytes } from "./upload/limits";
import type { ItemRefusal, QueueItem } from "./upload/queue";

export interface UploadListProps {
  items: readonly QueueItem[];
  onRetry: (id: string) => void;
  onRemove: (id: string) => void;
  onCancel: (id: string) => void;
}

const BUSY = [
  "queued",
  "hashing",
  "starting",
  "uploading",
  "joining",
  "waiting_network",
  "rate_limited",
];

export function refusalText(t: TFunction, name: string, refusal: ItemRefusal, accepted: string) {
  switch (refusal.reason) {
    case "type":
      return t("pick.refusedType", { name, accepted });
    case "size":
      return t("pick.refusedSize", {
        name,
        size: formatBytes(refusal.size),
        limit: formatBytes(refusal.limit),
      });
    case "empty":
      return t("pick.refusedEmpty", { name });
    case "count":
      return t("pick.refusedCountRow", { max: 50 });
  }
}

export function stateText(t: TFunction, item: QueueItem): string {
  if (item.refusal !== null) {
    return t("list.state.refused");
  }
  const snapshot = item.snapshot;
  if (snapshot === null) {
    return t("list.state.queued");
  }
  return t(`list.state.${snapshot.phase}`, { seconds: snapshot.retryInSeconds ?? 0 });
}

export function UploadList({ items, onRetry, onRemove, onCancel }: UploadListProps) {
  const { t } = useTranslation("import");
  const accepted = "pdf, docx, png, jpg, jpeg, webp, mp3, wav, m4a";
  return (
    <ul className="import-list" aria-label={t("list.region")}>
      {items.map((item) => {
        const snapshot = item.snapshot;
        const phase = snapshot?.phase ?? "queued";
        const busy = item.refusal === null && BUSY.includes(phase);
        const kindKey = item.fileClass === null ? "other" : item.fileClass;
        return (
          <li
            key={item.id}
            className="import-row"
            data-phase={item.refusal === null ? phase : "refused"}
          >
            <div className="import-row__main">
              <p className="import-row__name">{item.name}</p>
              <p className="import-row__meta">
                <Badge>{t(`list.kind.${kindKey}`)}</Badge>{" "}
                {t("list.size", { size: formatBytes(item.size) })}
                {snapshot?.file?.pages === undefined ? null : (
                  <> · {t("list.pages", { count: snapshot.file.pages })}</>
                )}
              </p>
              <p className="import-row__state" data-state={phase}>
                {stateText(t, item)}
              </p>
              {snapshot?.phase === "hashing" ? (
                <ProgressBar
                  label={t("list.hashLabel", { name: item.name })}
                  value={Math.round(snapshot.hashed * 100)}
                  max={100}
                />
              ) : null}
              {snapshot !== null &&
              ["uploading", "joining", "waiting_network", "rate_limited"].includes(phase) ? (
                <ProgressBar
                  label={t("list.uploadLabel", { name: item.name })}
                  value={snapshot.bytesDone}
                  max={snapshot.total}
                />
              ) : null}
              {item.refusal === null ? null : (
                <p className="import-row__error" role="alert">
                  {refusalText(t, item.name, item.refusal, accepted)}
                </p>
              )}
              {snapshot?.error === null || snapshot === null ? null : (
                <p className="import-row__error" role="alert">
                  {codeText(t, snapshot.error)}
                </p>
              )}
            </div>
            <div className="import-row__actions">
              {snapshot?.phase === "failed" && snapshot.retryable ? (
                <Button
                  variant="secondary"
                  aria-label={t("list.retryFile", { name: item.name })}
                  onClick={() => {
                    onRetry(item.id);
                  }}
                >
                  {t("list.retry")}
                </Button>
              ) : null}
              {busy ? (
                <Button
                  variant="secondary"
                  aria-label={t("list.cancelFile", { name: item.name })}
                  onClick={() => {
                    onCancel(item.id);
                  }}
                >
                  {t("list.cancel")}
                </Button>
              ) : (
                <Button
                  variant="danger-text"
                  aria-label={t("list.removeFile", { name: item.name })}
                  onClick={() => {
                    onRemove(item.id);
                  }}
                >
                  {t("list.remove")}
                </Button>
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );
}
