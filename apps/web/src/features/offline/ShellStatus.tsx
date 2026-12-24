import { Notice, OfflineBanner } from "@learn-ielts/ui";
import { skipToken, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type { Me } from "../../api/client";
import { ME_KEY } from "../../api/session";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { openQuestions } from "./ConflictList";
import { readConflicts } from "./store";
import { useStored, useWaiting } from "./use-stored";

/** The offline banner with what waits, and the changes that need an answer. */
export function ShellStatus() {
  const { t } = useTranslation("app");
  const { t: offlineText } = useTranslation("offline");
  const online = useOnlineStatus();
  const userId = useQuery<Me | null>({ queryKey: ME_KEY, queryFn: skipToken }).data?.id ?? "";
  const waiting = useWaiting(userId);
  const conflicts =
    useStored(userId, async () => openQuestions(await readConflicts(userId)).length) ?? 0;
  return (
    <>
      {online ? null : (
        <OfflineBanner>
          {waiting === 0 ? t("states.offline") : t("states.offlinePending", { count: waiting })}
        </OfflineBanner>
      )}
      {conflicts === 0 ? null : (
        <Notice kind="warning">
          <Link to="/settings#offline">{offlineText("shell.conflicts", { count: conflicts })}</Link>
        </Notice>
      )}
    </>
  );
}
