import type { LearningComponents } from "@learn-ielts/api";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import "../../test/idb";
import type { ApiClient } from "../../api/client";
import { uuidv7 } from "../../api/uuid";
import { FakeGateway } from "../../test/fake-gateway";
import { makeOfflineExercise, makeTopic } from "../../test/fake-sync";
import { cardId } from "../../test/fake-vocabulary";
import {
  USER,
  downloaded,
  dueCard,
  fakeAudioFiles,
  goOffline,
  goOnline,
} from "../../test/offline-harness";
import { appendReview, outboxKey, readOutbox, resetOutbox } from "../vocab/outbox";
import { deleteAnyway, keepTheirs, useMine } from "./conflicts";
import { resetOfflineEnv } from "./env";
import { write } from "./db";
import { queueGrammarAnswer } from "./queue";
import { readAlias, readCard, readConflicts, readQueue } from "./store";
import type { Queued } from "./store";
import { syncNow } from "./sync";

type Review = LearningComponents["schemas"]["ReviewInput"];

const review = (card: string): Review => ({
  op_id: uuidv7(),
  card_id: card,
  memory: "read",
  game: "flashcard",
  rating: "good",
  elapsed_ms: 1000,
  reviewed_at: new Date().toISOString(),
});

const PUSH = "POST /api/v1/sync/changes";
const REVIEWS = "POST /api/v1/sync/reviews";

let gateway: FakeGateway;
let api: ApiClient;

beforeEach(async () => {
  resetOutbox();
  fakeAudioFiles();
  gateway = new FakeGateway({ signedIn: true });
  gateway.vocabulary.cards = [dueCard(1), dueCard(2)];
  gateway.sync.grammar = [makeTopic("GR-1-01")];
  api = await downloaded(gateway);
});

afterEach(() => {
  resetOfflineEnv();
  vi.restoreAllMocks();
});

const meaning = async (id: string) => (await readCard(USER, id))?.meaning.en;

const editMeaning = async (id: string, value: string) => {
  const card = await api.getCard(id);
  const base = card.fields.find((item) => item.field === "meaning_en")?.revision ?? 0;
  return api.updateCard(id, [{ field: "meaning_en", base_revision: base, value }], uuidv7());
};

const serverCard = (id: string) => gateway.vocabulary.cards.find((card) => card.id === id);

const sync = () => syncNow(api, USER);

test("f13_r01_reviews_wait_for_the_card_ops", async () => {
  goOffline(gateway);
  await editMeaning(cardId(1), "new meaning");
  appendReview(USER, review(cardId(1)));
  goOnline(gateway);
  gateway.script(PUSH, { status: 500, code: "INTERNAL" });

  await sync();

  expect(gateway.count(REVIEWS)).toBe(0);
  expect(readOutbox(USER)).toHaveLength(1);
  expect(await readQueue(USER)).toHaveLength(1);

  await sync();
  expect(gateway.count(REVIEWS)).toBe(1);
  expect(readOutbox(USER)).toEqual([]);
  expect(await readQueue(USER)).toEqual([]);
  const paths = gateway.calls
    .filter((call) => call.method === "POST" && call.path.startsWith("/api/v1/sync/"))
    .map((call) => call.path);
  expect(paths.at(-2)).toBe("/api/v1/sync/changes");
  expect(paths.at(-1)).toBe("/api/v1/sync/reviews");
  expect(gateway.sync.pushes.at(-1)?.sent_at).toEqual(expect.any(String));
  expect(gateway.vocabulary.sentAt.at(-1)).toEqual(expect.any(String));
});

test("f13_r01_the_same_queue_sent_twice_is_counted_once", async () => {
  goOffline(gateway);
  await api.createCard({ headword: "lantern", meaning_en: "a lamp" }, uuidv7());
  appendReview(USER, review(cardId(1)));
  goOnline(gateway);
  gateway.script(PUSH, "reply_lost");

  await sync();
  expect(await readQueue(USER)).toHaveLength(1);

  // After a reload only the stored queue is left.
  await Promise.all([sync(), sync()]);
  expect(gateway.sync.applied).toHaveLength(1);
  expect(gateway.vocabulary.cards.filter((card) => card.headword === "lantern")).toHaveLength(1);
  expect(gateway.vocabulary.sentOps).toHaveLength(1);
  expect(await readQueue(USER)).toEqual([]);
  expect(localStorage.getItem(outboxKey(USER))).toBe("[]");
  const keys = gateway.sync.pushes.map((push) => push.key);
  expect(new Set(keys).size).toBe(keys.length);
});

test("f13_r01_merged_create_then_edit_and_delete", async () => {
  goOffline(gateway);
  const created = await api.createCard({ headword: "word1", meaning_en: "meaning 1" }, uuidv7());
  const id = "id" in created ? created.id : "";
  await api.updateCard(id, [{ field: "note", base_revision: 0, value: "seen twice" }], uuidv7());
  const local = await api.getCard(id);
  await api.deleteCard(id, local.revision, uuidv7());
  goOnline(gateway);

  await sync();

  expect(await readQueue(USER)).toEqual([]);
  expect(await readAlias(USER, id)).toBe(cardId(1));
  expect(await readCard(USER, id)).toBeNull();
  // The delete named the id of this device, so the card learnt before stays.
  expect(serverCard(cardId(1))).toBeDefined();
  expect((await api.getCard(id)).id).toBe(cardId(1));
});

test("f13_r01_field_conflict_keep_theirs_or_mine", async () => {
  goOffline(gateway);
  await editMeaning(cardId(1), "mine one");
  await editMeaning(cardId(2), "mine two");
  gateway.sync.editElsewhere(cardId(1), "meaning_en", "theirs one");
  gateway.sync.editElsewhere(cardId(2), "meaning_en", "theirs two");
  goOnline(gateway);

  await sync();

  const conflicts = await readConflicts(USER);
  expect(conflicts).toHaveLength(2);
  const [first, second] = [cardId(1), cardId(2)].map((id) =>
    conflicts.find((item) => item.kind === "field" && item.cardId === id),
  );
  expect(first).toMatchObject({ mine: "mine one", theirs: "theirs one" });
  expect(await meaning(cardId(1))).toBe("theirs one");
  if (first?.kind !== "field" || second?.kind !== "field") {
    throw new Error("Expected two field conflicts.");
  }

  await keepTheirs(USER, first);
  expect(serverCard(cardId(1))?.meaning.en).toBe("theirs one");
  await useMine(api, USER, second);
  expect(serverCard(cardId(2))?.meaning.en).toBe("mine two");
  expect(await meaning(cardId(2))).toBe("mine two");
  expect(await readConflicts(USER)).toEqual([]);
});

test("f13_r01_field_conflict_with_equal_values_is_not_asked", async () => {
  goOffline(gateway);
  await editMeaning(cardId(1), "same words");
  gateway.sync.editElsewhere(cardId(1), "meaning_en", "same words");
  goOnline(gateway);
  await sync();
  expect(await readConflicts(USER)).toEqual([]);
  expect(await readQueue(USER)).toEqual([]);
});

describe("f13_r01_delete_against_edit_asks", () => {
  test("a refused delete can be kept or repeated", async () => {
    goOffline(gateway);
    await api.deleteCard(cardId(1), 3, uuidv7());
    await api.deleteCard(cardId(2), 3, uuidv7());
    gateway.sync.editElsewhere(cardId(1), "note", "edited");
    gateway.sync.editElsewhere(cardId(2), "note", "edited");
    goOnline(gateway);

    await sync();

    const asked = await readConflicts(USER);
    expect(asked.map((item) => item.kind)).toEqual(["delete_refused", "delete_refused"]);
    expect(await readCard(USER, cardId(1))).not.toBeNull();
    const [first, second] = [cardId(1), cardId(2)].map((id) =>
      asked.find((item) => item.kind === "delete_refused" && item.cardId === id),
    );
    if (first?.kind !== "delete_refused" || second?.kind !== "delete_refused") {
      throw new Error("Expected two refused deletes.");
    }
    await keepTheirs(USER, first);
    await deleteAnyway(api, USER, second);
    expect(serverCard(cardId(1))).toBeDefined();
    expect(serverCard(cardId(2))).toBeUndefined();
    expect(await readCard(USER, cardId(2))).toBeNull();
    expect(await readConflicts(USER)).toEqual([]);
  });

  test("an edit that brought a card back asks to keep or delete it", async () => {
    goOffline(gateway);
    await editMeaning(cardId(1), "mine");
    gateway.sync.deleteElsewhere(cardId(1));
    goOnline(gateway);

    await sync();

    const [asked] = await readConflicts(USER);
    expect(asked).toMatchObject({ kind: "edit_of_deleted", cardId: cardId(1), alive: true });
    if (asked?.kind !== "edit_of_deleted") {
      throw new Error("Expected an edit of a deleted card.");
    }
    await deleteAnyway(api, USER, asked);
    expect(serverCard(cardId(1))).toBeUndefined();
    expect(await readConflicts(USER)).toEqual([]);
  });

  test("an edit of a card that stayed deleted shows my values", async () => {
    goOffline(gateway);
    await editMeaning(cardId(1), "my words");
    // The server keeps it deleted when its meaning now has another card.
    vi.spyOn(gateway.sync, "handle").mockImplementationOnce((_method, _url, body) => {
      const ops = (body as { ops: { op_id: string }[] }).ops;
      gateway.sync.deleteElsewhere(cardId(1));
      return new Response(
        JSON.stringify({
          applied: ops.map((op) => op.op_id),
          duplicates: [],
          rejected: [],
          merged: [],
          conflicts: [
            {
              op_id: ops[0]?.op_id,
              card_id: cardId(1),
              kind: "deleted_but_edited",
              fields: [{ field: "meaning_en", current_revision: 2 }],
            },
          ],
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    });
    goOnline(gateway);

    await sync();

    const asked = await readConflicts(USER);
    expect(asked).toHaveLength(1);
    expect(asked[0]).toMatchObject({
      kind: "edit_of_deleted",
      alive: false,
      mine: [{ field: "meaning_en", value: "my words" }],
    });
    expect(await readCard(USER, cardId(1))).toBeNull();
  });
});

test("f13_r01_future_time_stays_and_is_sent_again_with_a_new_key", async () => {
  goOffline(gateway);
  await editMeaning(cardId(1), "later");
  goOnline(gateway);
  gateway.sync.refuseKind = { op: "card_edit", code: "FUTURE_TIME" };

  const first = await sync();
  expect(first.clock).toBe(true);
  const [kept] = await readQueue(USER);
  expect(kept?.future).toBe(true);
  expect(await meaning(cardId(1))).toBe("later");

  gateway.sync.refuseKind = null;
  const second = await sync();
  expect(second.clock).toBe(false);
  expect(await readQueue(USER)).toEqual([]);
  expect(serverCard(cardId(1))?.meaning.en).toBe("later");
  const [one, two] = gateway.sync.pushes;
  expect(two?.ops[0]?.op_id).toBe(one?.ops[0]?.op_id);
  expect(two?.key).not.toBe(one?.key);
});

describe("f13_r01_a_slow_reply_leaves_a_newer_change_alone", () => {
  /** While the reply is on its way another tab empties the queue and the learner edits again. */
  const replaceDuringTheSend = async () => {
    goOffline(gateway);
    await editMeaning(cardId(1), "first");
    goOnline(gateway);
    const [sent] = await readQueue(USER);
    const push = api.pushSyncChanges;
    let newer: Queued | undefined;
    vi.spyOn(api, "pushSyncChanges").mockImplementationOnce(async (...args) => {
      const result = await push(...args);
      await write((tx) => tx.del("queue", sent?.key ?? ""));
      goOffline(gateway);
      await editMeaning(cardId(2), "second");
      [newer] = await readQueue(USER);
      goOnline(gateway);
      return result;
    });
    await sync();
    expect(newer?.key).toBe(sent?.key);
    return newer;
  };

  test("when the server took the old one", async () => {
    const newer = await replaceDuringTheSend();
    expect(await readQueue(USER)).toEqual([newer]);

    await sync();
    expect(serverCard(cardId(1))?.meaning.en).toBe("first");
    expect(serverCard(cardId(2))?.meaning.en).toBe("second");
    expect(await readQueue(USER)).toEqual([]);
  });

  test.each(["FUTURE_TIME", "NOT_FOUND"] as const)(
    "when the server refused the old one with %s",
    async (code) => {
      gateway.sync.refuseKind = { op: "card_edit", code };
      const newer = await replaceDuringTheSend();
      expect(await readQueue(USER)).toEqual([newer]);
      // The tab that took the old one out has told the learner.
      expect(await readConflicts(USER)).toEqual([]);
    },
  );
});

test("f13_r01_a_second_refusal_does_not_replace_the_first_notice", async () => {
  for (const id of [cardId(1), cardId(2)]) {
    goOffline(gateway);
    await editMeaning(id, "lost");
    goOnline(gateway);
    gateway.sync.refuseKind = { op: "card_edit", code: "INVALID" };
    await sync();
  }
  expect((await readConflicts(USER)).map((item) => item.label)).toEqual(["word1", "word2"]);
});

describe("f13_r01_changes_of_a_card_wait_for_its_refused_create", () => {
  const addWithNote = async () => {
    goOffline(gateway);
    const created = await api.createCard({ headword: "lantern", meaning_en: "a lamp" }, uuidv7());
    const id = "id" in created ? created.id : "";
    await api.updateCard(id, [{ field: "note", base_revision: 0, value: "seen twice" }], uuidv7());
    gateway.sync.refuseKind = { op: "card_create", code: "FUTURE_TIME" };
    return id;
  };

  test("the note reaches the server once the create does", async () => {
    const id = await addWithNote();
    goOnline(gateway);

    expect((await sync()).clock).toBe(true);

    expect((await readQueue(USER)).map((entry) => entry.op.op)).toEqual([
      "card_create",
      "card_edit",
    ]);
    expect(await readConflicts(USER)).toEqual([]);
    expect(await readCard(USER, id)).toMatchObject({ headword: "lantern", note: "seen twice" });

    gateway.sync.refuseKind = null;
    await sync();
    expect(serverCard(id)).toMatchObject({ headword: "lantern", note: "seen twice" });
    expect(await readQueue(USER)).toEqual([]);
    expect(await readConflicts(USER)).toEqual([]);
  });

  test("a delete waits too", async () => {
    const id = await addWithNote();
    await api.deleteCard(id, (await api.getCard(id)).revision, uuidv7());
    goOnline(gateway);
    await sync();
    expect(await readQueue(USER)).toHaveLength(3);
    expect(await readCard(USER, id)).toBeNull();

    gateway.sync.refuseKind = null;
    await sync();
    expect(serverCard(id)).toBeUndefined();
    expect(await readQueue(USER)).toEqual([]);
    expect(await readConflicts(USER)).toEqual([]);
  });

  test("a bad change is dropped without losing the card", async () => {
    const id = await addWithNote();
    const [, edit] = await readQueue(USER);
    gateway.sync.refuse.set(edit?.op.op_id ?? "", "INVALID");
    goOnline(gateway);
    await sync();
    expect((await readQueue(USER)).map((entry) => entry.op.op)).toEqual(["card_create"]);
    expect(await readConflicts(USER)).toEqual([
      expect.objectContaining({ kind: "rejected", label: "lantern" }),
    ]);
    expect(await readCard(USER, id)).toMatchObject({ headword: "lantern", note: null });
  });

  test("nothing waits for a create that was refused for good", async () => {
    const id = await addWithNote();
    gateway.sync.refuseKind = { op: "card_create", code: "INVALID" };
    goOnline(gateway);
    await sync();
    expect(await readQueue(USER)).toEqual([]);
    expect(await readConflicts(USER)).toHaveLength(2);
    expect(await readCard(USER, id)).toBeNull();
  });
});

test("f13_r01_rejected_ops_are_named_not_silently_dropped", async () => {
  goOffline(gateway);
  await editMeaning(cardId(1), "lost edit");
  await queueGrammarAnswer(USER, {
    topic: "GR-1-01",
    exerciseId: makeOfflineExercise(1).exercise_id,
    value: "walks",
  });
  goOnline(gateway);
  const [edit, answer] = await readQueue(USER);
  gateway.sync.refuse.set(edit?.op.op_id ?? "", "NOT_FOUND");
  gateway.sync.refuse.set(answer?.op.op_id ?? "", "INVALID");

  await sync();

  expect(await readQueue(USER)).toEqual([]);
  const notices = await readConflicts(USER);
  expect(notices).toEqual([
    expect.objectContaining({ kind: "rejected", label: "word1", grammar: false }),
    expect.objectContaining({ kind: "rejected", grammar: true }),
  ]);
  // The refused edit is taken back from the copy on this device.
  expect(await meaning(cardId(1))).toBe("meaning 1");
});

test("f13_r01_editing_a_field_twice_offline_keeps_revisions_right", async () => {
  goOffline(gateway);
  await editMeaning(cardId(1), "one");
  await editMeaning(cardId(1), "two");
  let queue = await readQueue(USER);
  expect(queue).toHaveLength(1);
  expect(queue[0]?.op).toMatchObject({ edits: [{ base_revision: 2, value: "two" }] });
  expect((await readCard(USER, cardId(1)))?.revision).toBe(4);

  // Once a send was tried the op is left alone: the server may have it.
  goOnline(gateway);
  gateway.script(PUSH, "network");
  await sync();
  goOffline(gateway);
  await editMeaning(cardId(1), "three");
  queue = await readQueue(USER);
  expect(queue.map((entry) => entry.attempted)).toEqual([true, false]);
  expect(queue[1]?.op).toMatchObject({ edits: [{ base_revision: 3, value: "three" }] });

  const local = await api.getCard(cardId(1));
  expect(local.revision).toBe(5);
  await api.deleteCard(cardId(1), local.revision, uuidv7());
  goOnline(gateway);
  await sync();
  expect(serverCard(cardId(1))).toBeUndefined();
  expect(await readConflicts(USER)).toEqual([]);
});

test("f13_r01_a_new_card_starts_at_revision_one_with_fields_at_zero", async () => {
  goOffline(gateway);
  const created = await api.createCard({ headword: "lantern" }, uuidv7());
  const id = "id" in created ? created.id : "";
  expect(created).toMatchObject({ revision: 1, fields: [] });
  await api.updateCard(id, [{ field: "meaning_en", base_revision: 0, value: "a lamp" }], uuidv7());
  const card = await api.getCard(id);
  expect(card.revision).toBe(2);
  await api.deleteCard(id, card.revision, uuidv7());
  goOnline(gateway);
  await sync();
  expect(gateway.vocabulary.cards.some((item) => item.headword === "lantern")).toBe(false);
  expect(await readConflicts(USER)).toEqual([]);
});

test("f13_r01_review_states_update_local_due_dates", async () => {
  appendReview(USER, review(cardId(1)));
  const due = "2099-01-01T00:00:00Z";
  gateway.vocabulary.syncStates = () => [{ card_id: cardId(1), memory: "read", due_at: due }];

  await sync();

  expect(readOutbox(USER)).toEqual([]);
  goOffline(gateway);
  const queue = await api.getReviewQueue(true);
  expect(queue.items.map((item) => item.card_id)).toEqual([cardId(2)]);
});

test("f13_r03_grammar_answers_are_queued_and_sent_together_per_topic", async () => {
  goOffline(gateway);
  for (let n = 0; n < 150; n += 1) {
    await queueGrammarAnswer(USER, {
      topic: n % 2 === 0 ? "GR-1-01" : "GR-1-02",
      exerciseId: makeOfflineExercise(n).exercise_id,
      value: "walks",
    });
  }
  for (let n = 150; n < 260; n += 1) {
    await queueGrammarAnswer(USER, {
      topic: "GR-1-03",
      exerciseId: makeOfflineExercise(n).exercise_id,
      value: "walks",
    });
  }
  goOnline(gateway);

  await sync();

  expect(gateway.sync.grammarAnswers).toHaveLength(260);
  const topicOf = (id: string) => {
    const n = Number(id.slice(-4));
    return n >= 150 ? "GR-1-03" : n % 2 === 0 ? "GR-1-01" : "GR-1-02";
  };
  const perCall = gateway.sync.pushes.map(
    (push) =>
      new Set(
        push.ops.flatMap((op) => (op.op === "grammar_answer" ? [topicOf(op.exercise_id)] : [])),
      ),
  );
  for (const push of gateway.sync.pushes) {
    expect(push.ops.length).toBeLessThanOrEqual(200);
    expect(JSON.stringify(push).length).toBeLessThan(512 * 1024);
  }
  for (const topic of ["GR-1-01", "GR-1-02", "GR-1-03"]) {
    expect(perCall.filter((topics) => topics.has(topic))).toHaveLength(1);
  }
});

test("f13_r01_an_exam_or_a_busy_server_keeps_everything", async () => {
  goOffline(gateway);
  await editMeaning(cardId(1), "kept");
  goOnline(gateway);
  for (const [status, code] of [
    [401, "UNAUTHENTICATED"],
    [409, "EXAM_IN_PROGRESS"],
    [429, "RATE_LIMITED"],
    [503, "UNAVAILABLE"],
  ] as const) {
    // A 401 is tried once more after a silent refresh.
    gateway.script(
      PUSH,
      ...(status === 401
        ? [
            { status, code },
            { status, code },
          ]
        : [{ status, code }]),
    );
    await sync();
    expect(await readQueue(USER)).toHaveLength(1);
  }
});

test("f13_r02_the_change_feed_updates_the_downloaded_cards", async () => {
  gateway.sync.editElsewhere(cardId(1), "meaning_en", "from the other device");
  gateway.sync.deleteElsewhere(cardId(2));

  await sync();

  expect(await meaning(cardId(1))).toBe("from the other device");
  expect(await readCard(USER, cardId(2))).toBeNull();
  const before = gateway.count("GET /api/v1/sync/changes");
  gateway.sync.examOpen = true;
  await sync();
  expect(gateway.count("GET /api/v1/sync/changes")).toBe(before + 1);
});
