import { Button } from "@learn-ielts/ui";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../../api/context";
import type { GuidedSession } from "../../../api/daily";
import { useGroupStart } from "../practice/use-group-start";
import type { RoomReady } from "../practice/use-group-start";

const POLL_MS = 5000;
const POLL_FOR_MS = 120_000;

interface Props {
  session: GuidedSession;
  offline: boolean;
  busy: boolean;
  report: (attemptId: string) => Promise<RoomReady>;
  reload: () => void;
  onNext: () => void;
  onFinish: () => void;
}

function createKeyStore(sessionId: string) {
  const name = `learn-ielts.guided-attempt.${sessionId}`;
  // A browser that refuses storage only loses the reuse of the attempt after a reload.
  return {
    read: () => {
      try {
        return sessionStorage.getItem(name);
      } catch {
        return null;
      }
    },
    write: (key: string | null) => {
      try {
        if (key === null) {
          sessionStorage.removeItem(name);
        } else {
          sessionStorage.setItem(name, key);
        }
      } catch {
        // Nothing to keep it in.
      }
    },
  };
}

export function ListenStep(props: Props) {
  return props.session.attempt_id === null ? (
    <Start {...props} />
  ) : (
    <Waiting {...props} attemptId={props.session.attempt_id} />
  );
}

function Start({ session, offline, busy, report, onFinish }: Props) {
  const { t } = useTranslation("guided");
  const api = useApi();
  const keyStore = useMemo(() => createKeyStore(session.session_id), [session.session_id]);
  const { starting, problem, start } = useGroupStart(session.section_id, {
    beforeRoom: report,
    keyStore,
  });
  const [noGroups, setNoGroups] = useState(false);
  const [reading, setReading] = useState(false);
  const [unread, setUnread] = useState(false);

  const begin = async () => {
    setReading(true);
    setUnread(false);
    try {
      const test = await api.getTest(session.test_id);
      const positions = (
        test.sections.find((section) => section.id === session.section_id)?.groups ?? []
      )
        .filter((group) => group.part === session.part)
        .map((group) => group.position);
      if (positions.length === 0) {
        setNoGroups(true);
      } else {
        await start(positions, { reveal: "at_end" });
      }
    } catch {
      setUnread(true);
    } finally {
      setReading(false);
    }
  };

  if (noGroups) {
    return (
      <>
        <p>{t("listen.noGroups")}</p>
        <Button disabled={offline || busy} onClick={onFinish}>
          {t("wrap.finish")}
        </Button>
      </>
    );
  }
  return (
    <>
      <p>{t("listen.lead")}</p>
      {problem?.kind === "open" ? (
        <p role="alert">
          {t("listen.openTest")}{" "}
          <Link to={`/practice/${problem.attemptId}`}>{t("listen.openLink")}</Link>
        </p>
      ) : unread || problem !== null ? (
        <p role="alert">{t("listen.failed")}</p>
      ) : null}
      <Button loading={starting || reading} disabled={offline} onClick={() => void begin()}>
        {t("listen.start")}
      </Button>
    </>
  );
}

function Waiting({
  session,
  offline,
  busy,
  reload,
  onNext,
  attemptId,
}: Props & { attemptId: string }) {
  const { t } = useTranslation("guided");
  const waiting = session.result === null;
  const check = useCallback(() => {
    reload();
  }, [reload]);

  useEffect(() => {
    if (!waiting) {
      return;
    }
    const since = Date.now();
    const timer = setInterval(() => {
      if (Date.now() - since > POLL_FOR_MS) {
        clearInterval(timer);
      } else if (document.visibilityState === "visible") {
        check();
      }
    }, POLL_MS);
    return () => {
      clearInterval(timer);
    };
  }, [waiting, check]);

  if (session.result !== null) {
    return (
      <>
        <p role="status">{t("result", session.result)}</p>
        <Button disabled={offline || busy} onClick={onNext}>
          {t("next")}
        </Button>
      </>
    );
  }
  return (
    <>
      <p role="status">{t("listen.waiting")}</p>
      <p>
        <Link to={`/practice/${attemptId}`} className="ui-button ui-button--primary">
          {t("listen.continue")}
        </Link>
      </p>
      <Button variant="secondary" disabled={offline} onClick={check}>
        {t("listen.check")}
      </Button>
    </>
  );
}
