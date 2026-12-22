import { Button } from "@learn-ielts/ui";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useNavigate } from "react-router";

import type { DailyItem } from "../../api/daily";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { useExplainLanguages } from "../grammar/explain-lang";
import { useCachedMe } from "../settings/queries";
import { currentItem, itemPath, itemTitle } from "./items";
import { clearRun, useOpenGuided, useRun } from "./run-store";
import { hasFieldCode, useDailySession, useDailyWrites } from "./use-daily";
import "./home.css";

const HIDDEN_ON = ["/", "/login", "/welcome"];
const GUIDED_PATH = "/listening/guided";

interface BarProps {
  userId: string;
  run: string | null;
  guided: string | null;
  finished: boolean;
  onFinished: (pathname: string) => void;
}

/** Follows a run of today's session and an open listening lesson across the screens. */
export function RunBar() {
  const userId = useCachedMe()?.id ?? null;
  const { pathname } = useLocation();
  const run = useRun(userId);
  const guided = useOpenGuided(userId);
  const [finishedAt, setFinishedAt] = useState<string | null>(null);
  // The message belongs to the page where the run ended: a new run or another page ends it.
  if (finishedAt !== null && (run !== null || finishedAt !== pathname)) {
    setFinishedAt(null);
  }
  const idle = run === null && guided === null && finishedAt === null;
  if (userId === null || idle || HIDDEN_ON.includes(pathname)) {
    return null;
  }
  return (
    <Bar
      userId={userId}
      run={run}
      guided={guided}
      finished={finishedAt !== null}
      onFinished={setFinishedAt}
    />
  );
}

function Bar({ userId, run, guided, finished, onFinished }: BarProps) {
  const { t } = useTranslation("home");
  const location = useLocation();
  const navigate = useNavigate();
  const online = useOnlineStatus();
  const languages = useExplainLanguages();
  const session = useDailySession(run !== null);
  const { progress } = useDailyWrites();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);

  const data = session.data?.data;
  const stale = run !== null && data !== undefined && data.date !== run;
  useEffect(() => {
    if (stale) {
      clearRun(userId);
    }
  }, [stale, userId]);

  const items = run === null || data === undefined || stale ? null : data.items;
  const running = items?.find((item) => item.state === "in_progress");
  const next = items === null ? undefined : currentItem(items);
  const showFinished = finished || (items !== null && next === undefined);
  const guidedLink =
    guided !== null && location.pathname !== GUIDED_PATH
      ? `${GUIDED_PATH}?session=${guided}`
      : null;
  // While the guided item runs, the lesson link takes the place of "Back to it": one link, not two.
  const runningGuided = running?.kind === "listening_guided";
  const backToGuided = guidedLink !== null && !runningGuided;
  if (items === null && !showFinished && !backToGuided) {
    return null;
  }

  const act = async (work: () => Promise<void>) => {
    setBusy(true);
    setFailed(false);
    try {
      await work();
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };
  const open = async (item: DailyItem) => {
    await progress(item.item_id, "in_progress");
    await navigate(itemPath(item));
  };
  const doneNext = (item: DailyItem) =>
    act(async () => {
      const after = await progress(item.item_id, "done").catch(async (error: unknown) => {
        if (!hasFieldCode(error, "ALREADY_DONE")) {
          throw error;
        }
        return (await session.refetch()).data?.data;
      });
      const following = after === undefined ? undefined : currentItem(after.items);
      if (following === undefined) {
        clearRun(userId);
        onFinished(location.pathname);
      } else {
        await open(following);
      }
    });
  const pause = (item: DailyItem) =>
    act(async () => {
      await progress(item.item_id, "paused");
      clearRun(userId);
      await navigate("/");
    });
  const disabled = !online || busy;

  return (
    <section className="run-bar" aria-label={t("bar.label")}>
      {running !== undefined ? (
        <div className="run-bar__row">
          <p className="run-bar__text" role="status">
            {itemTitle(running, languages, t)}
          </p>
          {runningGuided && guidedLink !== null ? (
            <Link className="run-bar__link" to={guidedLink}>
              {t("bar.guided")}
            </Link>
          ) : location.pathname === itemPath(running) ? null : (
            <Link className="run-bar__link" to={itemPath(running)}>
              {t("bar.back")}
            </Link>
          )}
          <Button disabled={disabled} onClick={() => void doneNext(running)}>
            {t("bar.doneNext")}
          </Button>
          <Button variant="secondary" disabled={disabled} onClick={() => void pause(running)}>
            {t("bar.pause")}
          </Button>
        </div>
      ) : showFinished ? (
        <div className="run-bar__row">
          <p className="run-bar__text" role="status">
            {t("bar.finished")}
          </p>
          <Link className="run-bar__link" to="/">
            {t("bar.home")}
          </Link>
        </div>
      ) : next !== undefined ? (
        <div className="run-bar__row">
          <p className="run-bar__text" role="status">
            {t("bar.next", { title: itemTitle(next, languages, t) })}
          </p>
          <Button disabled={disabled} onClick={() => void act(() => open(next))}>
            {t("bar.continue")}
          </Button>
        </div>
      ) : null}
      {failed ? (
        <p className="run-bar__error" role="alert">
          {t("problem.failed")}
        </p>
      ) : null}
      {backToGuided ? (
        <div className="run-bar__row">
          <Link className="run-bar__link" to={guidedLink}>
            {t("bar.guided")}
          </Link>
        </div>
      ) : null}
    </section>
  );
}
