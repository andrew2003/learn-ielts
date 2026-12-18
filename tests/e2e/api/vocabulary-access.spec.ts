import { randomUUID } from "node:crypto";

import { expect, test } from "@playwright/test";

import words from "../../fixtures/vocabulary-e2e.json" with { type: "json" };
import { asRecord, listField, textField } from "../src/json";
import { pooledUser } from "../src/users";
import type { SignedInUser } from "../src/users";

async function call(
  user: SignedInUser,
  method: string,
  path: string,
  body?: unknown,
  status = 200,
): Promise<Record<string, unknown>> {
  const reply = await user.client.send(method, path, {
    jar: user.jar,
    ...(body === undefined ? {} : { body }),
  });
  expect(reply.status, `${method} ${path} ${reply.text}`).toBe(status);
  return asRecord(reply.json, path);
}

interface Ids {
  cardId: string;
  importId: string;
  deckId: string;
  collocationId: string;
  sessionId: string;
}

/** Every vocabulary call with a record id in its path, each with a body the owner could send. */
function calls(ids: Ids): { method: string; path: string; body?: unknown }[] {
  const card = `/api/v1/cards/${ids.cardId}`;
  const deck = `/api/v1/decks/${ids.deckId}`;
  const collocation = `/api/v1/collocations/${ids.collocationId}`;
  const note = { ops: [{ field: "note", base_revision: 0, value: "mine now" }] };
  return [
    { method: "GET", path: card },
    { method: "PATCH", path: card, body: note },
    { method: "DELETE", path: `${card}?revision=1` },
    { method: "POST", path: `${card}/restore` },
    {
      method: "POST",
      path: `${card}/contexts`,
      body: { sentence: "A second sentence with quartz.", source_kind: "manual" },
    },
    { method: "POST", path: `${card}/state`, body: { state: "suspended" } },
    { method: "POST", path: `${card}/verify-cambridge`, body: { verified: true } },
    { method: "POST", path: `${card}/autofill` },
    { method: "GET", path: `${card}/clips` },
    { method: "POST", path: `/api/v1/cards/imports/${ids.importId}/commit`, body: {} },
    { method: "GET", path: deck },
    { method: "PATCH", path: deck, body: { title: "Mine now" } },
    { method: "DELETE", path: deck },
    { method: "POST", path: `${deck}/add`, body: {} },
    { method: "GET", path: collocation },
    { method: "PATCH", path: collocation, body: note },
    { method: "DELETE", path: `${collocation}?revision=1` },
    { method: "POST", path: `${collocation}/restore` },
    {
      method: "POST",
      path: `/api/v1/collocations/sessions/${ids.sessionId}/answers`,
      body: { op_id: randomUUID(), collocation_id: ids.collocationId, step: "notice", value: "" },
    },
  ];
}

async function makeVocabulary(user: SignedInUser): Promise<Ids> {
  const card = await call(
    user,
    "POST",
    "/api/v1/cards",
    {
      headword: "quartz",
      meaning_vi: words.cardMeaning,
      context: { sentence: "The quartz was on the desk.", source_kind: "manual" },
    },
    201,
  );
  const preview = await call(
    user,
    "POST",
    "/api/v1/cards/imports",
    { kind: "paste", text: words.importRow },
    201,
  );
  const deck = await call(user, "POST", "/api/v1/decks", { title: "Stones" }, 201);
  const deckId = textField(deck, "id");
  const cardId = textField(card, "id");
  await call(user, "PATCH", `/api/v1/decks/${deckId}`, { add_card_ids: [cardId] });
  const collocation = await call(
    user,
    "POST",
    "/api/v1/collocations",
    {
      phrase: "steady progress",
      pattern: "adj_noun",
      meaning_vi: words.collocationMeaning,
      example: "We made steady progress this year.",
    },
    201,
  );
  const session = await call(user, "POST", "/api/v1/collocations/sessions", {});
  return {
    cardId,
    importId: textField(preview, "import_id"),
    deckId,
    collocationId: textField(collocation, "id"),
    sessionId: textField(session, "id"),
  };
}

async function snapshot(user: SignedInUser, ids: Ids) {
  return {
    card: await call(user, "GET", `/api/v1/cards/${ids.cardId}`),
    deck: await call(user, "GET", `/api/v1/decks/${ids.deckId}`),
    collocation: await call(user, "GET", `/api/v1/collocations/${ids.collocationId}`),
  };
}

test("f07_r01_r14_user_b_cannot_reach_user_a_vocabulary", async () => {
  const userA = await pooledUser("first");
  const userB = await pooledUser("second");
  const ids = await makeVocabulary(userA);
  const before = await snapshot(userA, ids);
  const unknownIds: Ids = {
    cardId: randomUUID(),
    importId: randomUUID(),
    deckId: randomUUID(),
    collocationId: randomUUID(),
    sessionId: randomUUID(),
  };

  const unknown = calls(unknownIds);
  for (const [index, request] of calls(ids).entries()) {
    const options = {
      jar: userB.jar,
      ...(request.body === undefined ? {} : { body: request.body }),
    };
    const theirs = await userB.client.send(request.method, request.path, options);
    const missing = await userB.client.send(request.method, unknown[index]?.path ?? "", options);
    const label = `${request.method} ${request.path}`;
    expect(theirs.status, `${label} ${theirs.text}`).toBe(404);
    expect(theirs.contentType, label).toContain("application/problem+json");
    expect(missing.status, `${label} ${missing.text}`).toBe(404);
    for (const field of ["status", "type", "title", "code"]) {
      expect(asRecord(theirs.json, "answer")[field], `${label} ${field}`).toEqual(
        asRecord(missing.json, "answer")[field],
      );
    }
  }

  // `kind` is not a record id: a round only ever draws from the caller's own cards.
  const round = await userB.client.send("POST", "/api/v1/games/patch_sentence/rounds", {
    jar: userB.jar,
    body: {},
  });
  expect(round.status, round.text).toBe(404);
  expect(round.text).not.toContain(ids.cardId);
  expect(round.text).not.toContain("quartz");

  const opId = randomUUID();
  const synced = await call(userB, "POST", "/api/v1/sync/reviews", {
    items: [
      {
        op_id: opId,
        card_id: ids.cardId,
        memory: "read",
        game: "flashcard",
        rating: "again",
        elapsed_ms: 1000,
        reviewed_at: new Date().toISOString(),
      },
    ],
  });
  expect(synced["rejected"]).toEqual([{ op_id: opId, code: "UNKNOWN_CARD" }]);
  expect(synced["applied"]).toEqual([]);

  const own = await call(userB, "POST", "/api/v1/decks", { title: "Empty" }, 201);
  const ownPath = `/api/v1/decks/${textField(own, "id")}`;
  const added = await userB.client.send("PATCH", ownPath, {
    jar: userB.jar,
    body: { add_card_ids: [ids.cardId] },
  });
  expect(added.status, added.text).toBeGreaterThanOrEqual(400);
  expect(added.status, added.text).toBeLessThan(500);
  expect(listField(await call(userB, "GET", ownPath), "items")).toEqual([]);

  // Whatever the answer is, A's deck (compared below) must not grow.
  const intruder = await userB.client.send("POST", "/api/v1/cards", {
    jar: userB.jar,
    body: { headword: "gypsum", deck_id: ids.deckId },
  });
  expect(intruder.status, intruder.text).toBeLessThan(500);

  expect(await snapshot(userA, ids)).toEqual(before);
});
