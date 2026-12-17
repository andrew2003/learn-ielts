import { useState } from "react";

import { useApi } from "../../../api/context";
import { ApiError } from "../../../api/errors";
import type { Card, CardContextInput } from "../../../api/vocabulary";
import { intentKeys } from "../intent";
import { isLocked, orLocked } from "../query";

export type SaveState = "saved" | "full" | "saveFailed" | null;

export function useSaveSentence(
  cardId: string,
  onCard: (card: Card) => void,
  onLocked: () => void,
) {
  const api = useApi();
  const [write] = useState(intentKeys);
  const [outcome, setOutcome] = useState<{ of: string; state: SaveState } | null>(null);
  const [busy, setBusy] = useState(false);

  const save = async (body: CardContextInput) => {
    const of = JSON.stringify(body);
    setBusy(true);
    setOutcome(null);
    try {
      const card = await orLocked(write(body, (key) => api.addCardContext(cardId, body, key)));
      if (isLocked(card)) {
        onLocked();
        return false;
      }
      onCard(card);
      setOutcome({ of, state: "saved" });
      return true;
    } catch (error) {
      const full =
        error instanceof ApiError &&
        error.errors.some((item) => item.field === "contexts" && item.code === "TOO_MANY");
      setOutcome({ of, state: full ? "full" : "saveFailed" });
      return false;
    } finally {
      setBusy(false);
    }
  };

  /** How saving this very body went; nothing when the last save was of another sentence. */
  const stateFor = (body: CardContextInput): SaveState =>
    outcome?.of === JSON.stringify(body) ? outcome.state : null;

  return { save, busy, outcome, stateFor };
}
