import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef } from "react";
import { useNavigate } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { markSignedOut } from "../../api/session";
import { uuidv7 } from "../../api/uuid";

/** Ends the session on the server, then forgets everything this tab knew. */
export function useLogout() {
  const api = useApi();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const key = useRef<string | null>(null);

  return useMutation({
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
    onSuccess: () => {
      key.current = null;
      markSignedOut(queryClient);
      void navigate("/login", { replace: true });
    },
  });
}
