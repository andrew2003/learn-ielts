import { Notice } from "@learn-ielts/ui";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../api/context";
import { Page } from "../../app/Page";
import { DraftsList } from "./DraftsList";
import { FilePicker } from "./FilePicker";
import { LimitsPanel } from "./LimitsPanel";
import { StartImport } from "./StartImport";
import { UploadList, stateText } from "./UploadList";
import { UploadQueue } from "./upload/queue";
import type { QueueItem } from "./upload/queue";
import { uploadServices } from "./upload/services";

const ACTIVE = ["hashing", "starting", "uploading", "joining"];

export function ImportPage() {
  const { t } = useTranslation("import");
  const api = useApi();
  const [queue] = useState(() => new UploadQueue(api, uploadServices()));
  const items = useSyncExternalStore(queue.subscribe, queue.getItems);
  const [message, setMessage] = useState<string | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const phases = useRef(new Map<string, string>());
  const top = useRef<HTMLDivElement>(null);

  useEffect(
    () => () => {
      queue.dispose();
    },
    [queue],
  );

  useEffect(() => {
    const changed: QueueItem[] = [];
    const seen = new Map<string, string>();
    for (const item of items) {
      const phase = item.refusal === null ? (item.snapshot?.phase ?? "queued") : "refused";
      seen.set(item.id, phase);
      const before = phases.current.get(item.id);
      if (
        before !== undefined &&
        before !== phase &&
        ["done", "failed", "waiting_network", "cancelled"].includes(phase)
      ) {
        changed.push(item);
      }
    }
    phases.current = seen;
    if (changed.length > 0) {
      setAnnouncement(
        changed
          .map((item) => t("list.announce", { name: item.name, state: stateText(t, item) }))
          .join(". "),
      );
    }
  }, [items, t]);

  useEffect(() => {
    const warn = (event: BeforeUnloadEvent) => {
      if (items.some((item) => ACTIVE.includes(item.snapshot?.phase ?? ""))) {
        event.preventDefault();
      }
    };
    window.addEventListener("beforeunload", warn);
    return () => {
      window.removeEventListener("beforeunload", warn);
    };
  }, [items]);

  const onFiles = (files: File[]) => {
    const result = queue.add(files);
    const lines: string[] = [];
    if (result.duplicates > 0) {
      lines.push(t("pick.duplicate", { count: result.duplicates }));
    }
    if (result.overLimit > 0) {
      lines.push(t("pick.refusedCount", { max: 50, count: result.overLimit }));
    }
    setMessage(lines.length === 0 ? null : lines.join(" "));
  };

  return (
    <Page title={t("title")}>
      <p>{t("lead")}</p>
      <div ref={top} tabIndex={-1} />
      <LimitsPanel />
      <FilePicker onFiles={onFiles} />
      {message === null ? null : <Notice kind="warning">{message}</Notice>}
      <section aria-labelledby="import-files">
        <h2 id="import-files">{t("list.title")}</h2>
        {items.length === 0 ? (
          <p>{t("list.empty")}</p>
        ) : (
          <UploadList
            items={items}
            onRetry={(id) => {
              queue.retry(id);
            }}
            onRemove={(id) => {
              queue.remove(id);
            }}
            onCancel={(id) => {
              void queue.cancel(id);
            }}
          />
        )}
      </section>
      <div className="ui-visually-hidden" role="status" aria-live="polite">
        {announcement}
      </div>
      <StartImport items={items} />
      <DraftsList
        onAddFiles={() => {
          top.current?.scrollIntoView();
          top.current?.focus();
        }}
      />
    </Page>
  );
}
