import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";

import { useApi } from "../../../api/context";
import { ApiError, NetworkError } from "../../../api/errors";
import type { ListeningLevel, PlacementRequest } from "../../../api/learning";
import { uuidv7 } from "../../../api/uuid";
import { SUGGESTED_KEY } from "../suggested/use-suggested";

const LEVEL_KEY = ["listening-level"] as const;

export function useLevel() {
  const api = useApi();
  return useQuery({ queryKey: LEVEL_KEY, queryFn: () => api.getListeningLevel(), retry: false });
}

/** Saves a placement; pressing again after a failure repeats the same write. */
export function usePlacement(onSaved: (level: ListeningLevel) => void) {
  const api = useApi();
  const client = useQueryClient();
  const sent = useRef<{ body: string; key: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<unknown>(null);

  const place = async (request: PlacementRequest) => {
    if (saving) {
      return;
    }
    const body = JSON.stringify(request);
    const key = sent.current?.body === body ? sent.current.key : uuidv7();
    sent.current = { body, key };
    setSaving(true);
    setError(null);
    try {
      const level = await api.placeListeningLevel(request, key);
      sent.current = null;
      client.setQueryData(LEVEL_KEY, level);
      void client.invalidateQueries({ queryKey: SUGGESTED_KEY });
      onSaved(level);
    } catch (failure) {
      const again =
        failure instanceof NetworkError ||
        (failure instanceof ApiError && (failure.status >= 500 || failure.status === 429));
      if (!again) {
        sent.current = null;
      }
      setError(failure);
    } finally {
      setSaving(false);
    }
  };

  return {
    place,
    saving,
    error,
    reset: () => {
      setError(null);
    },
  };
}
