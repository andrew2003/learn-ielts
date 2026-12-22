import { Button, EmptyState, LoadingState, Notice, ProgressBar } from "@learn-ielts/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useSearchParams } from "react-router";

import { useApi } from "../../../api/context";
import type { GuidedSession, GuidedStep, GuidedUpdate } from "../../../api/daily";
import { ApiError } from "../../../api/errors";
import type { Versioned } from "../../../api/profile";
import { useSession } from "../../../api/session";
import { useActionKeys } from "../../../api/use-action-keys";
import { uuidv7 } from "../../../api/uuid";
import { Page } from "../../../app/Page";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { dailyReason } from "../../home/reason-text";
import { clearGuided, writeGuided } from "../../home/run-store";
import { useCompleteDailyItem } from "../../home/use-complete-item";
import { isExamError } from "../../vocab/query";
import type { RoomReady } from "../practice/use-group-start";
import { KeywordsStep } from "./KeywordsStep";
import { ListenStep } from "./ListenStep";
import { DiagnoseStep, FixStep, WrapUp } from "./ReviewSteps";
import { StepClock } from "./StepClock";
import "./guided.css";

const guidedKey = (sessionId: string) => ["guided", sessionId] as const;

function Locked() {
  const { t } = useTranslation("guided");
  return (
    <>
      <Notice kind="warning">{t("locked")}</Notice>
      <p>
        <Link to="/">{t("toHome")}</Link>
      </p>
    </>
  );
}

function Offline() {
  const { t } = useTranslation("guided");
  return (
    <>
      <Notice kind="warning">{t("offlineEmpty")}</Notice>
      <p>
        <Link to="/">{t("toHome")}</Link>
      </p>
    </>
  );
}

function Finished({ result }: { result: GuidedSession["result"] }) {
  const { t } = useTranslation("guided");
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  return (
    <div className="guided-stack">
      <h2 ref={heading} tabIndex={-1}>
        {t("finished.title")}
      </h2>
      {result === null ? null : <p>{t("result", result)}</p>}
      <p className="guided-row">
        <Link to="/" className="ui-button ui-button--primary">
          {t("toHome")}
        </Link>
        <Link to="/listening/learn" className="ui-button ui-button--secondary">
          {t("toListening")}
        </Link>
      </p>
    </div>
  );
}

function Loading({ onRetry }: { onRetry: () => void }) {
  const { t } = useTranslation("guided");
  return <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={onRetry} />;
}

export function GuidedPage() {
  const { t } = useTranslation("guided");
  const [params] = useSearchParams();
  const sessionId = params.get("session");
  const userId = useSession().data?.id;
  return (
    <Page title={t("title")}>
      {userId === undefined ? null : sessionId === null ? (
        <Starter userId={userId} />
      ) : (
        <Lesson key={sessionId} userId={userId} sessionId={sessionId} />
      )}
    </Page>
  );
}

/** Asks for the open lesson once and puts it in the address, so a reload never makes another. */
function Starter({ userId }: { userId: string }) {
  const { t } = useTranslation("guided");
  const api = useApi();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const online = useOnlineStatus();
  const [, setParams] = useSearchParams();
  const [key] = useState(() => uuidv7());
  const start = useQuery({
    queryKey: ["guided-start", key],
    queryFn: () => api.startGuidedSession(key),
    staleTime: Infinity,
    gcTime: 0,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const started = start.data;

  useEffect(() => {
    if (started !== undefined) {
      queryClient.setQueryData(guidedKey(started.data.session_id), started);
      writeGuided(userId, started.data.session_id);
      setParams({ session: started.data.session_id }, { replace: true });
    }
  }, [started, queryClient, setParams, userId]);

  if (isExamError(start.error)) {
    return <Locked />;
  }
  if (start.error instanceof ApiError && start.error.code === "NO_CONTENT") {
    return (
      <EmptyState
        message={t("noContent.message")}
        action={<Button onClick={() => void navigate("/import")}>{t("noContent.upload")}</Button>}
      />
    );
  }
  if (started === undefined && !online) {
    return <Offline />;
  }
  if (start.isError) {
    return <QueryError error={start.error} onRetry={() => void start.refetch()} />;
  }
  return <Loading onRetry={() => void start.refetch()} />;
}

function Lesson({ userId, sessionId }: { userId: string; sessionId: string }) {
  const { t } = useTranslation("guided");
  const api = useApi();
  const queryClient = useQueryClient();
  const online = useOnlineStatus();
  const once = useActionKeys();
  const complete = useCompleteDailyItem();
  const [locked, setLocked] = useState(false);
  const [problem, setProblem] = useState<"changed" | "failed" | null>(null);
  const [busy, setBusy] = useState(false);
  const query = useQuery<Versioned<GuidedSession>>({
    queryKey: guidedKey(sessionId),
    queryFn: () => api.getGuidedSession(sessionId),
    refetchOnMount: "always",
  });
  const { refetch } = query;
  const reload = useCallback(() => {
    void refetch();
  }, [refetch]);
  const session = query.data?.data;
  const state = session?.state;
  const missing = query.error instanceof ApiError && query.error.status === 404;

  useEffect(() => {
    if (missing || state === "finished") {
      clearGuided(userId);
    } else if (state === "open") {
      writeGuided(userId, sessionId);
    }
  }, [missing, state, userId, sessionId]);

  const update = useCallback(
    async (body: GuidedUpdate): Promise<RoomReady> => {
      const etag =
        queryClient.getQueryData<Versioned<GuidedSession>>(guidedKey(sessionId))?.etag ?? "";
      setBusy(true);
      setProblem(null);
      try {
        const answer = await once(`${etag}:${JSON.stringify(body)}`, (key) =>
          api.updateGuidedSession(sessionId, body, etag, key),
        );
        await queryClient.cancelQueries({ queryKey: guidedKey(sessionId) });
        queryClient.setQueryData(guidedKey(sessionId), answer);
        return "ok";
      } catch (error) {
        if (isExamError(error)) {
          setLocked(true);
        } else if (error instanceof ApiError && error.status === 404) {
          await refetch();
          return "missing";
        } else if (error instanceof ApiError && error.status === 412) {
          setProblem("changed");
          await refetch();
        } else if (
          error instanceof ApiError &&
          error.errors.some((item) => item.code === "ALREADY_FINISHED")
        ) {
          await refetch();
        } else {
          setProblem("failed");
        }
        return "failed";
      } finally {
        setBusy(false);
      }
    },
    [api, once, queryClient, refetch, sessionId],
  );
  const report = useCallback((attemptId: string) => update({ attempt_id: attemptId }), [update]);
  const lock = useCallback(() => {
    setLocked(true);
  }, []);
  const finish = async () => {
    if ((await update({ finished: true })) === "ok") {
      clearGuided(userId);
      await complete({ kind: "listening_guided" });
    }
  };

  if (locked || isExamError(query.error)) {
    return <Locked />;
  }
  if (missing) {
    return (
      <>
        <p>{t("notFound")}</p>
        <Link to="/listening/learn">{t("toListening")}</Link>
      </>
    );
  }
  if (session === undefined) {
    if (!online) {
      return <Offline />;
    }
    return query.isError ? (
      <QueryError error={query.error} onRetry={reload} />
    ) : (
      <Loading onRetry={reload} />
    );
  }
  if (session.state === "finished") {
    return <Finished result={session.result} />;
  }
  const disabled = !online || busy;
  const go = (step: GuidedStep) => () => void update({ step });
  return (
    <div className="guided-stack">
      {online ? null : <Notice kind="warning">{t("offline")}</Notice>}
      {problem === null ? null : (
        <Notice kind={problem === "changed" ? "warning" : "error"}>
          <span role="alert">{t(`problem.${problem}`)}</span>
        </Notice>
      )}
      <Step session={session} />
      {session.step === "keywords" ? (
        <>
          <KeywordsStep
            words={session.keywords}
            userId={userId}
            offline={!online}
            onLocked={lock}
          />
          <Button disabled={disabled} onClick={go("listen")}>
            {t("next")}
          </Button>
        </>
      ) : session.step === "listen" ? (
        <ListenStep
          session={session}
          offline={!online}
          busy={busy}
          report={report}
          reload={reload}
          onNext={go("diagnose")}
          onFinish={() => void finish()}
        />
      ) : session.step === "diagnose" ? (
        <DiagnoseStep session={session} disabled={disabled} onNext={go("fix")} />
      ) : session.step === "fix" ? (
        <FixStep session={session} disabled={disabled} onNext={go("wrap_up")} />
      ) : (
        <WrapUp session={session} disabled={disabled} onNext={() => void finish()} />
      )}
    </div>
  );
}

/** Where the learner is: the step number, its name (which takes focus on a change) and the clock. */
function Step({ session }: { session: GuidedSession }) {
  const { t } = useTranslation("guided");
  const { t: home } = useTranslation("home");
  const heading = useRef<HTMLHeadingElement>(null);
  const shown = useRef(session.step);
  const index = session.steps.findIndex((entry) => entry.step === session.step);
  const minutes = session.steps[index]?.minutes ?? 0;

  useEffect(() => {
    if (shown.current !== session.step) {
      shown.current = session.step;
      heading.current?.focus();
    }
  }, [session.step]);

  return (
    <div>
      <ProgressBar label={t("progress")} value={index + 1} max={session.steps.length} />
      <p className="guided-muted">
        {t("stepOf", { current: index + 1, total: session.steps.length })}
      </p>
      <h2 ref={heading} tabIndex={-1}>
        {t(`step.${session.step}`)}
      </h2>
      {index === 0 ? <p>{dailyReason(home, session.reason)}</p> : null}
      <StepClock
        key={session.step}
        id={`${session.session_id}.${session.step}`}
        minutes={minutes}
      />
    </div>
  );
}
