import { Button, ConfirmDialog, LoadingState, Notice, ProgressBar } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { Me } from "../../api/client";
import { ME_KEY, useSession } from "../../api/session";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { useSettings } from "../../app/settings";
import { unsentCount } from "../room/store/answers";
import { ConflictList } from "./ConflictList";
import { offlineIsVolatile } from "./db";
import { deleteDownload, downloadPack } from "./download";
import type { DownloadSummary } from "./download";
import { refreshAfterSync } from "./OfflineSync";
import { audioIndex, readCards, readConflicts, readPack, readPersisted, readQueue } from "./store";
import { syncNow } from "./sync";
import { useStored, useWaiting } from "./use-stored";
import "./offline.css";

/** iPhone and iPad; an iPad says it is a Mac, but a Mac has no touch screen. */
const onApplePhone = (): boolean =>
  /iPad|iPhone|iPod/.test(navigator.userAgent) ||
  (navigator.userAgent.includes("Macintosh") && navigator.maxTouchPoints > 1);

async function summary(userId: string) {
  const pack = await readPack(userId);
  const cards = pack === null ? [] : await readCards(userId);
  const audio = pack === null ? {} : await audioIndex(userId);
  const bytes =
    pack === null
      ? 0
      : new TextEncoder().encode(JSON.stringify([pack, cards])).length +
        Object.values(audio).reduce((sum, size) => sum + size, 0);
  const queue = await readQueue(userId);
  return {
    pack,
    cards: cards.length,
    bytes,
    persisted: await readPersisted(userId),
    clock: queue.some((entry) => entry.future === true),
    conflicts: await readConflicts(userId),
    // Answers of an exam leave from the exam page only.
    exam: await unsentCount(userId).catch(() => 0),
    volatile: offlineIsVolatile(),
  };
}

type Phase =
  | { kind: "idle" }
  | { kind: "working"; done: number; total: number }
  | { kind: "failed" }
  | { kind: "exam" };

export function OfflineSection() {
  const { t } = useTranslation("offline");
  const api = useApi();
  const queries = useQueryClient();
  const online = useOnlineStatus();
  const { language } = useSettings();
  const { hash } = useLocation();
  const userId = useSession().data?.id ?? "";
  const stored = useStored(userId, () => summary(userId));
  const waiting = useWaiting(userId);
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const [outcome, setOutcome] = useState<DownloadSummary | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [sending, setSending] = useState(false);
  const region = useRef<HTMLElement>(null);
  const loaded = stored !== undefined;
  useEffect(() => {
    if (loaded && hash === "#offline") {
      region.current?.focus();
    }
  }, [hash, loaded]);

  const current = () => queries.getQueryData<Me | null>(ME_KEY)?.id === userId;

  const download = async () => {
    setPhase({ kind: "working", done: 0, total: 0 });
    setOutcome(null);
    try {
      setOutcome(
        await downloadPack(api, userId, (done, total) => {
          setPhase({ kind: "working", done, total });
        }),
      );
      setPhase({ kind: "idle" });
      await refreshAfterSync(queries);
    } catch (error) {
      const exam = error instanceof ApiError && error.code === "EXAM_IN_PROGRESS";
      setPhase({ kind: exam ? "exam" : "failed" });
    }
  };

  const send = async () => {
    setSending(true);
    try {
      await syncNow(api, userId, current);
      await refreshAfterSync(queries);
    } finally {
      setSending(false);
    }
  };

  const pack = stored?.pack ?? null;
  const skipped = outcome?.audioSkipped ?? pack?.audio_skipped ?? 0;
  const capped = outcome?.audioCapped ?? pack?.audio_capped ?? false;
  const working = phase.kind === "working";
  const action =
    phase.kind === "failed"
      ? "download.retry"
      : pack === null
        ? "download.first"
        : "download.again";
  const size = new Intl.NumberFormat(language, { maximumFractionDigits: 1 }).format(
    // Small downloads still show as something rather than "0 MB".
    Math.max((stored?.bytes ?? 0) / (1024 * 1024), 0.1),
  );

  return (
    <section
      ref={region}
      id="offline"
      tabIndex={-1}
      className="settings-section offline-section"
      aria-labelledby="settings-offline"
    >
      <h2 id="settings-offline">{t("title")}</h2>
      <p>{t("lead")}</p>
      {stored === undefined ? (
        <LoadingState label={t("loading")} retryLabel={t("retry")} />
      ) : (
        <>
          {stored.volatile ? <Notice kind="warning">{t("volatile")}</Notice> : null}
          {stored.clock ? <Notice kind="warning">{t("clock")}</Notice> : null}
          {pack === null ? (
            <p>{t("info.none")}</p>
          ) : (
            <ul className="offline-info">
              <li>
                {t("info.when", {
                  date: new Intl.DateTimeFormat(language, {
                    dateStyle: "medium",
                    timeStyle: "short",
                  }).format(new Date(pack.downloaded_at)),
                })}
              </li>
              <li>{t("info.cards", { count: stored.cards })}</li>
              <li>{t("info.topics", { count: pack.grammar.length })}</li>
              <li>{t("info.patterns", { count: pack.errors.length })}</li>
              <li>{t("info.size", { size })}</li>
            </ul>
          )}
          {pack !== null && skipped > 0 ? (
            <Notice kind="warning">{t("audio.skipped", { count: skipped })}</Notice>
          ) : null}
          {pack !== null && capped ? <Notice kind="warning">{t("audio.capped")}</Notice> : null}
          {pack !== null && stored.persisted === false ? (
            <Notice kind="warning">{t("persist.refused")}</Notice>
          ) : null}
          {onApplePhone() ? <Notice kind="info">{t("ios")}</Notice> : null}
          {phase.kind === "failed" ? <Notice kind="error">{t("download.failed")}</Notice> : null}
          {phase.kind === "exam" ? <Notice kind="warning">{t("download.exam")}</Notice> : null}
          {phase.kind === "working" ? (
            <div role="status">
              <p>{t("download.working")}</p>
              {phase.total === 0 ? null : (
                <ProgressBar
                  label={t("download.audio", { done: phase.done, total: phase.total })}
                  value={phase.done}
                  max={phase.total}
                />
              )}
            </div>
          ) : null}
          {online ? null : <p>{t("download.offline")}</p>}
          <div className="offline-row">
            <Button
              disabled={!online || working}
              onClick={() => {
                void download();
              }}
            >
              {t(action)}
            </Button>
            {pack === null ? null : (
              <Button
                variant="secondary"
                disabled={working}
                onClick={() => {
                  setConfirming(true);
                }}
              >
                {t("delete.button")}
              </Button>
            )}
          </div>
          {waiting === 0 || !online ? null : (
            <div className="offline-row">
              <p>{t("waiting", { count: waiting })}</p>
              <Button
                variant="secondary"
                loading={sending}
                onClick={() => {
                  void send();
                }}
              >
                {t("sendNow")}
              </Button>
            </div>
          )}
          {online && stored.exam > 0 ? <p className="offline-muted">{t("waitingExam")}</p> : null}
          <ConflictList userId={userId} conflicts={stored.conflicts} />
        </>
      )}
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        title={t("delete.title")}
        description={t("delete.message")}
        closeLabel={t("close")}
        confirmLabel={t("delete.confirm")}
        cancelLabel={t("delete.cancel")}
        danger
        onConfirm={() => {
          setConfirming(false);
          setOutcome(null);
          void deleteDownload(userId);
        }}
      />
    </section>
  );
}
