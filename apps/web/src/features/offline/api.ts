import type { ApiClient, Me } from "../../api/client";
import { ApiError, NetworkError, NotDownloadedError } from "../../api/errors";
import type { Card } from "../../api/vocabulary";
import { queuedMemories } from "../vocab/outbox";
import { listPage, reviewQueue, withStoredAudio, withoutLinks } from "./cards";
import { write } from "./db";
import { purgeDownloaded } from "./purge";
import { queueCreate, queueDelete, queueEdit, takeBackDelete } from "./queue";
import {
  audioIndex,
  examOpen,
  readAlias,
  readCard,
  readCards,
  readPack,
  readQueue,
  saveMe,
  savedMe,
  userKey,
} from "./store";
import type { PackRecord } from "./store";
import { syncNow, until } from "./sync";

const offline = (): boolean => !navigator.onLine;

/** Throws what the server answers while an exam is open. */
async function guardExam(userId: string): Promise<void> {
  if (await examOpen(userId)) {
    throw new ApiError({ status: 409, code: "EXAM_IN_PROGRESS" });
  }
}

/**
 * Answers from the downloaded copy when the server cannot be reached, and queues card changes
 * until they can be sent. Only a lost connection is replaced, never an answer of the server.
 */
export function withOffline(base: ApiClient, currentUser: () => string | null): ApiClient {
  async function fromDevice<T>(
    remote: () => Promise<T>,
    local: (userId: string, pack: PackRecord) => Promise<T>,
  ): Promise<T> {
    const userId = currentUser();
    if (userId === null) {
      return remote();
    }
    let lost: NetworkError | null = null;
    if (!offline()) {
      try {
        return await remote();
      } catch (error) {
        if (!(error instanceof NetworkError)) {
          throw error;
        }
        lost = error;
      }
    }
    const pack = await readPack(userId);
    if (pack === null) {
      throw lost ?? new NotDownloadedError();
    }
    await guardExam(userId);
    return local(userId, pack);
  }

  const heldCards = async (userId: string): Promise<Card[]> => {
    const stored = await audioIndex(userId);
    return (await readCards(userId)).map((card) => withStoredAudio(card, userId, stored));
  };

  const heldCard = async (userId: string, cardId: string): Promise<Card> => {
    const card = await readCard(userId, cardId);
    if (card === null) {
      throw new ApiError({ status: 404, code: "NOT_FOUND" });
    }
    return withStoredAudio(card, userId, await audioIndex(userId));
  };

  /** Keeps the downloaded copy in step with a change made on the server. */
  async function keep(userId: string, card: Card): Promise<void> {
    if ((await readPack(userId)) !== null) {
      await write((tx) => tx.put("cards", userKey(userId, card.id), withoutLinks(card)));
    }
  }

  /** Kept so the app can open offline; another learner's copy does not stay. */
  async function remember(me: Me, alive: () => boolean): Promise<void> {
    const saved = await savedMe();
    if (saved !== null && saved.id !== me.id) {
      await purgeDownloaded(saved.id);
    }
    await saveMe(me, alive);
  }

  /** Sends what waits first, so that a change never overtakes an earlier one. */
  async function mustWait(userId: string): Promise<boolean> {
    if (offline()) {
      return true;
    }
    if ((await readQueue(userId)).length === 0) {
      return false;
    }
    await syncNow(base, userId, () => currentUser() === userId);
    return (await readQueue(userId)).length > 0;
  }

  /** A change of a card: to the server, or into the queue when it cannot go there now. */
  async function change<T>(
    userId: string,
    cardId: string,
    remote: (id: string) => Promise<T>,
    queued: (id: string) => Promise<T>,
  ): Promise<T> {
    const id = (await readAlias(userId, cardId)) ?? cardId;
    const held = (await readCard(userId, id)) !== null;
    if (held && (await mustWait(userId))) {
      return queued(id);
    }
    try {
      return await remote(id);
    } catch (error) {
      if (held && error instanceof NetworkError) {
        return queued(id);
      }
      throw error;
    }
  }

  return {
    ...base,
    verifyOtp: async (input, key) => {
      const session = await base.verifyOtp(input, key);
      await remember(session.user, until(session.user.id));
      return session;
    },
    getMe: async () => {
      if (offline()) {
        const saved = await savedMe();
        if (saved !== null) {
          return saved;
        }
      }
      const asked = currentUser();
      const alive = asked === null ? () => true : until(asked);
      let me: Me;
      try {
        me = await base.getMe();
      } catch (error) {
        const saved = await savedMe();
        if (saved !== null && error instanceof NetworkError) {
          return saved;
        }
        if (saved !== null && error instanceof ApiError && error.status === 401) {
          await purgeDownloaded(saved.id);
        }
        throw error;
      }
      // Not waited for: the pages that ask who is signed in must not wait for the disk.
      void remember(me, alive);
      return me;
    },
    getReviewQueue: (games) =>
      fromDevice(
        () => base.getReviewQueue(games),
        async (userId) => reviewQueue(await heldCards(userId), queuedMemories(userId), Date.now()),
      ),
    listCards: (query, cursor) =>
      fromDevice(
        () => base.listCards(query, cursor),
        async (userId) => listPage(await readCards(userId), query, cursor),
      ),
    getCard: async (cardId) => {
      const userId = currentUser();
      if (userId === null) {
        return base.getCard(cardId);
      }
      const id = (await readAlias(userId, cardId)) ?? cardId;
      const waiting = (await readQueue(userId)).some(
        ({ op }) => op.op !== "grammar_answer" && op.card_id === id,
      );
      if (waiting && (await readCard(userId, id)) !== null) {
        await guardExam(userId);
        return heldCard(userId, id);
      }
      return fromDevice(
        () => base.getCard(id),
        () => heldCard(userId, id),
      );
    },
    listErrorPatterns: (query, cursor) =>
      fromDevice(
        () => base.listErrorPatterns(query, cursor),
        (_, pack) => {
          const items = pack.errors
            .map((detail) => detail.pattern)
            .filter((item) => query.skill === undefined || item.skill === query.skill)
            .filter(
              (item) =>
                query.tab === "all" || (item.status === "fixed") === (query.tab === "fixed"),
            )
            .sort((a, b) => b.priority - a.priority)
            .slice(0, query.limit);
          return Promise.resolve({ items, next_cursor: null, has_more: false });
        },
      ),
    getErrorPattern: (patternId, cursor, limit) =>
      fromDevice(
        () => base.getErrorPattern(patternId, cursor, limit),
        (_, pack) => {
          const detail = pack.errors.find((item) => item.pattern.id === patternId);
          return detail === undefined
            ? Promise.reject(new NotDownloadedError())
            : Promise.resolve({ ...detail, next_cursor: null, has_more: false });
        },
      ),
    createCard: async (body, key) => {
      const userId = currentUser();
      if (userId === null) {
        return base.createCard(body, key);
      }
      if (!(await mustWait(userId))) {
        try {
          const result = await base.createCard(body, key);
          await keep(userId, "card" in result ? result.card : result);
          return result;
        } catch (error) {
          if (!(error instanceof NetworkError) || (await readPack(userId)) === null) {
            throw error;
          }
        }
      }
      return queueCreate(userId, body);
    },
    updateCard: async (cardId, edits, key) => {
      const userId = currentUser();
      if (userId === null) {
        return base.updateCard(cardId, edits, key);
      }
      return change(
        userId,
        cardId,
        async (id) => {
          const result = await base.updateCard(id, edits, key);
          await keep(userId, result.card);
          return result;
        },
        async (id) => {
          const result = await queueEdit(userId, id, edits);
          return {
            ...result,
            card: withStoredAudio(result.card, userId, await audioIndex(userId)),
          };
        },
      );
    },
    deleteCard: async (cardId, revision, key) => {
      const userId = currentUser();
      if (userId === null) {
        return base.deleteCard(cardId, revision, key);
      }
      return change(
        userId,
        cardId,
        async (id) => {
          await base.deleteCard(id, revision, key);
          await write((tx) => tx.del("cards", userKey(userId, id)));
        },
        (id) => queueDelete(userId, id),
      );
    },
    restoreCard: async (cardId, key) => {
      const userId = currentUser();
      const kept = userId === null ? null : await takeBackDelete(userId, cardId);
      if (userId !== null && kept !== null) {
        return withStoredAudio(kept, userId, await audioIndex(userId));
      }
      const card = await base.restoreCard(cardId, key);
      if (userId !== null) {
        await keep(userId, card);
      }
      return card;
    },
    setCardState: async (cardId, body, key) => {
      const userId = currentUser();
      const card = await base.setCardState(cardId, body, key);
      if (userId !== null) {
        await keep(userId, card);
      }
      return card;
    },
  };
}
