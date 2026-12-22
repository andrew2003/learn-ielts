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
import { unsentCount } from "../room/store/answers";
import { purgeUser } from "../room/store/purge";

/**
 * Ends the session on the server, then forgets everything this tab knew. When answers of an
 * exam were not sent yet it asks first, and after a sign-out it empties what this device kept.
 */
export function useLogout() {
  const { t } = useTranslation("room");
  const api = useApi();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const key = useRef<string | null>(null);
  const user = useRef<string | null>(null);
  const [unsent, setUnsent] = useState(0);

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
    void unsentCount(me.id)
      .catch(() => 0)
      .then((count) => {
        if (count > 0) {
          setUnsent(count);
        } else {
          run.mutate();
        }
      });
  };

  const dialog: ReactElement = createElement(ConfirmDialog, {
    open: unsent > 0,
    onOpenChange: (open: boolean) => {
      if (!open) {
        setUnsent(0);
      }
    },
    title: t("logoutWarning.title"),
    description: t("logoutWarning.message", { count: unsent }),
    closeLabel: t("logoutWarning.close"),
    confirmLabel: t("logoutWarning.confirm"),
    cancelLabel: t("logoutWarning.cancel"),
    danger: true,
    onConfirm: () => {
      setUnsent(0);
      run.mutate();
    },
  });

  return { mutate, isPending: run.isPending, isError: run.isError, error: run.error, dialog };
}
