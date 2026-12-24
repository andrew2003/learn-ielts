import { ConfirmDialog } from "@learn-ielts/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { createElement, useRef, useState } from "react";
import type { ReactElement } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { Me } from "../../api/client";
import { ME_KEY, markSignedOut } from "../../api/session";
import { uuidv7 } from "../../api/uuid";
import { clearGuided, clearRun } from "../home/run-store";
import { purgeAll } from "../offline/purge";
import { readQueue } from "../offline/store";
import { syncNow } from "../offline/sync";
import { unsentCount } from "../room/store/answers";
import { purgeUser } from "../room/store/purge";
import { waitingCount } from "../vocab/outbox";

/** How long signing out waits for a last send before it asks. */
const LAST_SEND_MS = 4000;

/** Card and grammar changes and reviews that the server does not have. */
const queuedCount = async (userId: string): Promise<number> =>
  (await readQueue(userId)).length + waitingCount(userId);

/**
 * Ends the session on the server, then forgets everything this tab knew. When something was not
 * sent yet it asks first, and after a sign-out it empties what this device kept.
 */
export function useLogout() {
  const { t } = useTranslation("room");
  const { t: offlineText } = useTranslation("offline");
  const api = useApi();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const key = useRef<string | null>(null);
  const user = useRef<string | null>(null);
  const [unsent, setUnsent] = useState({ count: 0, examOnly: true });
  const checking = useRef(false);

  const run = useMutation({
    mutationFn: async () => {
      key.current ??= uuidv7();
      try {
        await api.logout(key.current);
      } catch (error) {
        if (!(error instanceof ApiError && error.status === 401)) {
          throw error;
        }
      }
    },
    onSuccess: async () => {
      key.current = null;
      const userId = user.current;
      markSignedOut(queryClient);
      if (userId !== null) {
        clearRun(userId);
        clearGuided(userId);
        await purgeAll(userId).catch(() => undefined);
        await purgeUser(userId).catch(() => undefined);
      }
      void navigate("/login", { replace: true });
    },
  });

  const mutate = () => {
    const me = queryClient.getQueryData<Me | null>(ME_KEY);
    user.current = me?.id ?? null;
    if (me === null || me === undefined) {
      run.mutate();
      return;
    }
    if (checking.current) {
      return;
    }
    checking.current = true;
    void count(me.id)
      .then((waiting) => {
        if (waiting.count > 0) {
          setUnsent(waiting);
        } else {
          run.mutate();
        }
      })
      .finally(() => {
        checking.current = false;
      });
  };

  const count = async (userId: string) => {
    if (navigator.onLine && (await queuedCount(userId)) > 0) {
      const current = () => queryClient.getQueryData<Me | null>(ME_KEY)?.id === userId;
      await Promise.race([
        syncNow(api, userId, current).catch(() => undefined),
        new Promise((resolve) => setTimeout(resolve, LAST_SEND_MS)),
      ]);
    }
    const queued = await queuedCount(userId);
    const exam = await unsentCount(userId).catch(() => 0);
    return { count: queued + exam, examOnly: queued === 0 };
  };

  const dialog: ReactElement = createElement(ConfirmDialog, {
    open: unsent.count > 0,
    onOpenChange: (open: boolean) => {
      if (!open) {
        setUnsent((held) => ({ ...held, count: 0 }));
      }
    },
    title: unsent.examOnly ? t("logoutWarning.title") : offlineText("logout.title"),
    description: unsent.examOnly
      ? t("logoutWarning.message", { count: unsent.count })
      : offlineText("logout.message", { count: unsent.count }),
    closeLabel: t("logoutWarning.close"),
    confirmLabel: t("logoutWarning.confirm"),
    cancelLabel: t("logoutWarning.cancel"),
    danger: true,
    onConfirm: () => {
      setUnsent((held) => ({ ...held, count: 0 }));
      run.mutate();
    },
  });

  return { mutate, isPending: run.isPending, isError: run.isError, error: run.error, dialog };
}
