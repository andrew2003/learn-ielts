import { Badge, Button, EmptyState, Icon, LoadingState, Notice } from "@learn-ielts/ui";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "react-router";

import type { DailyItem, DailyOp, DailySession } from "../../api/daily";
import { ApiError } from "../../api/errors";
import { useSession } from "../../api/session";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { useExplainLanguages } from "../grammar/explain-lang";
import { EditDialog } from "./EditDialog";
import type { Editing } from "./EditDialog";
import { currentItem, itemPath, itemTitle } from "./items";
import { dailyReason } from "./reason-text";
import { clearRun, readRun, writeRun } from "./run-store";
import { useDailySession, useDailyWrites } from "./use-daily";

const PROBLEM_CODES = ["NOTHING_TO_ADD", "TOO_MANY_ITEMS", "ITEM_STARTED", "ALREADY_DONE"] as const;
type Problem = (typeof PROBLEM_CODES)[number] | "changed" | "failed";

function problemOf(error: unknown): Problem {
  if (error instanceof ApiError && (error.status === 412 || error.status === 404)) {
    return "changed";
  }
  if (error instanceof ApiError && error.status === 422) {
    const code = PROBLEM_CODES.find((known) => error.errors.some((item) => item.code === known));
    if (code !== undefined) {
      return code;
    }
  }
  return "failed";
}

const STATE_ICONS = {
  pending: "info",
  in_progress: "play",
  paused: "warning",
  done: "success",
} as const;

const TITLE_ID = "home-today";
const changeId = (itemId: string): string => `home-change-${itemId}`;
const orderOf = (items: readonly DailyItem[]): string => items.map((item) => item.item_id).join();

export function ExamCountdown() {
  const { t } = useTranslation("home");
  const days = useDailySession().data?.data.exam_in_days ?? null;
  if (days === null) {
    return null;
  }
  return <p>{days === 0 ? t("exam.today") : t("exam.days", { count: days })}</p>;
}

export function Today() {
  const { t } = useTranslation("home");
  const session = useDailySession();
  const online = useOnlineStatus();
  return (
    <section aria-labelledby={TITLE_ID}>
      <h2 id={TITLE_ID} tabIndex={-1}>
        {t("today.title")}
      </h2>
      {session.data !== undefined ? (
        <Session session={session.data.data} />
      ) : session.isError ? (
        <QueryError error={session.error} onRetry={() => void session.refetch()} />
      ) : online ? (
        <LoadingState
          label={t("loading")}
          retryLabel={t("retry")}
          onRetry={() => void session.refetch()}
        />
      ) : (
        <Notice kind="warning">
          {t("today.offlineEmpty")} <Link to="/vocabulary/review">{t("kind.vocab_review")}</Link>
        </Notice>
      )}
    </section>
  );
}

function Session({ session }: { session: DailySession }) {
  const { t } = useTranslation("home");
  const navigate = useNavigate();
  const online = useOnlineStatus();
  const languages = useExplainLanguages();
  const userId = useSession().data?.id ?? null;
  const { progress, patch, rebuild } = useDailyWrites();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const current = currentItem(session.items);
  const started = session.items.some((item) => item.state !== "pending");

  useEffect(() => {
    if (userId === null) {
      return;
    }
    const run = readRun(userId);
    if (run !== null && (run !== session.date || current === undefined)) {
      clearRun(userId);
    }
  }, [userId, session.date, current]);

  // A change disables or removes the button that had the focus, so what is left takes it once the
  // answered list is on screen.
  const focusNext = useRef<{ itemId: string | null; order: string | null } | null>(null);
  useEffect(() => {
    const wanted = focusNext.current;
    if (wanted === null || busy) {
      return;
    }
    if (wanted.order !== null && wanted.order !== orderOf(session.items)) {
      return;
    }
    focusNext.current = null;
    const button = wanted.itemId === null ? null : document.getElementById(changeId(wanted.itemId));
    (button ?? document.getElementById(TITLE_ID))?.focus();
  });

  const write = async (work: () => Promise<DailySession | null>, focusItem?: string | null) => {
    setBusy(true);
    setProblem(null);
    let answered: DailySession | null = null;
    try {
      answered = await work();
    } catch (error) {
      setProblem(problemOf(error));
    } finally {
      if (focusItem !== undefined) {
        const order = answered === null ? null : orderOf(answered.items);
        focusNext.current = { itemId: focusItem, order };
      }
      setBusy(false);
    }
  };
  const change = (op: DailyOp) => write(() => patch([op]), "item_id" in op ? op.item_id : null);
  const start = (item: DailyItem) => {
    if (!online) {
      void navigate(itemPath(item));
      return;
    }
    void write(async () => {
      await progress(item.item_id, "in_progress");
      if (userId !== null) {
        writeRun(userId, session.date);
      }
      await navigate(itemPath(item));
      return null;
    });
  };
  const disabled = !online || busy;

  return (
    <div className="home-stack">
      <p>{t("today.planned", { count: session.minutes_planned })}</p>
      {session.light ? <Notice kind="info">{t("today.light")}</Notice> : null}
      {online ? null : <Notice kind="warning">{t("today.offline")}</Notice>}
      {problem === null ? null : (
        <Notice kind={problem === "changed" ? "warning" : "error"}>
          <span role="alert">{t(`problem.${problem}`)}</span>
        </Notice>
      )}
      {session.state === "done" && session.items.length > 0 ? (
        <p role="status">{t("today.done")}</p>
      ) : null}
      {session.items.length === 0 ? <EmptyState message={t("today.empty")} /> : null}
      <ul className="home-items">
        {session.items.map((item, index) => (
          <li key={item.item_id} className="home-item">
            <h3>{itemTitle(item, languages, t)}</h3>
            <p className="home-row">
              <span>{t("minutes", { count: item.minutes })}</span>
              <span className="home-state">
                <Icon name={STATE_ICONS[item.state]} />
                <Badge tone={item.state === "done" ? "success" : "neutral"}>
                  {t(`state.${item.state}`)}
                </Badge>
              </span>
            </p>
            <p>{dailyReason(t, item.reason)}</p>
            <Button
              id={changeId(item.item_id)}
              variant="secondary"
              aria-expanded={open === item.item_id}
              onClick={() => {
                setOpen(open === item.item_id ? null : item.item_id);
              }}
            >
              {t("edit.change")}
            </Button>
            {open === item.item_id ? (
              <div className="home-row">
                <Button
                  variant="secondary"
                  disabled={disabled || index === 0}
                  onClick={() =>
                    void change({ op: "move", item_id: item.item_id, to_index: index - 1 })
                  }
                >
                  {t("edit.moveUp")}
                </Button>
                <Button
                  variant="secondary"
                  disabled={disabled || index === session.items.length - 1}
                  onClick={() =>
                    void change({ op: "move", item_id: item.item_id, to_index: index + 1 })
                  }
                >
                  {t("edit.moveDown")}
                </Button>
                {item.state === "pending" ? (
                  <Button
                    variant="secondary"
                    disabled={disabled}
                    onClick={() => {
                      setEditing({ mode: "replace", itemId: item.item_id });
                    }}
                  >
                    {t("edit.replace")}
                  </Button>
                ) : null}
                {item.state === "done" ? null : (
                  <Button
                    variant="secondary"
                    disabled={disabled}
                    onClick={() => void change({ op: "defer", item_id: item.item_id })}
                  >
                    {t("edit.defer")}
                  </Button>
                )}
                <Button
                  variant="secondary"
                  disabled={disabled}
                  onClick={() => void change({ op: "remove", item_id: item.item_id })}
                >
                  {t("edit.remove")}
                </Button>
              </div>
            ) : null}
          </li>
        ))}
      </ul>
      <div className="home-row">
        {current === undefined ? null : (
          <Button
            disabled={busy || (!online && current.kind !== "vocab_review")}
            onClick={() => {
              start(current);
            }}
          >
            {started ? t("today.continue") : t("today.start")}
          </Button>
        )}
        <Button
          variant="secondary"
          disabled={disabled}
          onClick={() => {
            setEditing({ mode: "add" });
          }}
        >
          {t("edit.add")}
        </Button>
        <Button
          variant="secondary"
          disabled={disabled}
          onClick={() => {
            setEditing({ mode: "rebuild", minutes: session.minutes_planned });
          }}
        >
          {t("edit.rebuild")}
        </Button>
      </div>
      <p>{t("numbers.week", { count: session.minutes_this_week })}</p>
      <p>{t("numbers.due", { count: session.due_words })}</p>
      <EditDialog
        editing={editing}
        offline={!online}
        onClose={() => {
          setEditing(null);
        }}
        onOp={(op) => void change(op)}
        onRebuild={(minutes) => void write(() => rebuild(minutes), null)}
      />
    </div>
  );
}
