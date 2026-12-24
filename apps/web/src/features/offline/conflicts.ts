import type { ApiClient } from "../../api/client";
import { ApiError, NetworkError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import { fieldValue } from "./cards";
import { write } from "./db";
import { prefixOf, readCard, userKey } from "./store";
import type { StoredConflict } from "./store";

type Of<K extends StoredConflict["kind"]> = Extract<StoredConflict, { kind: K }>;

export function dismiss(conflict: StoredConflict): Promise<void> {
  return write((tx) => tx.del("conflicts", conflict.key));
}

/** The server's state stays: only the question goes. */
export async function keepTheirs(userId: string, conflict: StoredConflict): Promise<void> {
  if (conflict.key.startsWith(prefixOf(userId))) {
    await dismiss(conflict);
  }
}

export async function useMine(
  api: ApiClient,
  userId: string,
  conflict: Of<"field">,
): Promise<void> {
  const { cardId, field, mine, currentRevision } = conflict;
  const result = await api.updateCard(
    cardId,
    [{ field, base_revision: currentRevision, value: mine }],
    uuidv7(),
  );
  const again = result.conflicts.find((item) => item.field === field);
  if (again === undefined) {
    await keepTheirs(userId, conflict);
    return;
  }
  // Changed once more in between: the question stays, with the newer value.
  await write((tx) =>
    tx.put("conflicts", conflict.key, {
      ...conflict,
      theirs: fieldValue(result.card, field),
      currentRevision: again.current_revision,
    }),
  );
}

export async function deleteAnyway(
  api: ApiClient,
  userId: string,
  conflict: Of<"delete_refused"> | Of<"edit_of_deleted">,
): Promise<void> {
  const { cardId } = conflict;
  const settled = () =>
    write((tx) => tx.delPrefix("conflicts", userKey(userId, "card", cardId, "")));
  let revision: number;
  try {
    revision = (await api.getServerCard(cardId)).revision;
  } catch (error) {
    if (error instanceof ApiError && error.status === 404) {
      await write((tx) => tx.del("cards", userKey(userId, cardId)));
      await settled();
      return;
    }
    if (!(error instanceof NetworkError)) {
      throw error;
    }
    revision = (await readCard(userId, cardId))?.revision ?? 0;
  }
  await api.deleteCard(cardId, revision, uuidv7());
  await settled();
}
