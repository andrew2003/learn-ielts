import type { SyncOp } from "../../api/sync";
import { uuidv7 } from "../../api/uuid";
import type {
  Card,
  CardEditOp,
  CardField,
  CardPage,
  CardQuery,
  CardSummary,
  CreateCardRequest,
  MemoryKind,
  ReviewItem,
  ReviewQueue,
} from "../../api/vocabulary";
import { memoryKey } from "../vocab/outbox";
import { offlineAudioUrl } from "./audio";
import { audioKey } from "./store";
import type { AudioIndex, FieldValue } from "./store";

const SESSION_SIZE = 200;
const CARDS_PER_MINUTE = 4;

const memory = (kind: MemoryKind) => ({
  memory: kind,
  enabled: true,
  due_at: null,
  reps: 0,
  lapses: 0,
});

/** A card made without a network. The server's copy replaces it after sending. */
export function newCard(cardId: string, request: CreateCardRequest, at: string): Card {
  const context = request.context;
  return {
    id: cardId,
    headword: request.headword,
    pos: request.pos ?? null,
    meaning: { vi: request.meaning_vi ?? null, en: request.meaning_en ?? null },
    state: "active",
    stage: "new",
    needs_check: false,
    memories: request.use_memory === true ? [memory("read"), memory("use")] : [memory("read")],
    ipa_uk: null,
    ipa_us: null,
    word_family: [],
    paraphrases: [],
    collocations: [],
    topic: null,
    cefr: null,
    note: null,
    image_url: null,
    audio_uk_url: null,
    audio_us_url: null,
    contexts:
      context === undefined
        ? []
        : [
            {
              ...context,
              id: uuidv7(),
              section_id: context.section_id ?? null,
              attempt_id: context.attempt_id ?? null,
              created_at: at,
            },
          ],
    fields: [],
    cambridge_checked_at: null,
    autofill: "idle",
    revision: 1,
    created_at: at,
    updated_at: at,
  };
}

export function fieldValue(card: Card, field: CardField): FieldValue {
  if (field === "meaning_en" || field === "meaning_vi") {
    return card.meaning[field === "meaning_en" ? "en" : "vi"];
  }
  return card[field];
}

export const fieldRevision = (card: Card, field: CardField): number =>
  card.fields.find((item) => item.field === field)?.revision ?? 0;

const LISTS: readonly CardField[] = ["word_family", "paraphrases", "collocations"];

/** The card with a field changed; `bump` counts it as one more change of the field. */
export function withField(card: Card, field: CardField, value: FieldValue, bump: boolean): Card {
  const fields = card.fields.filter((item) => item.field !== field);
  fields.push({
    field,
    source: "user",
    revision: fieldRevision(card, field) + (bump ? 1 : 0),
    can_restore: false,
  });
  if (field === "meaning_en" || field === "meaning_vi") {
    const key = field === "meaning_en" ? "en" : "vi";
    return { ...card, fields, meaning: { ...card.meaning, [key]: value as string | null } };
  }
  return { ...card, fields, [field]: LISTS.includes(field) ? (value ?? []) : value };
}

function withEdits(card: Card, edits: readonly CardEditOp[], at: string): Card {
  const next = edits.reduce(
    (held, edit) => withField(held, edit.field, edit.value ?? null, true),
    card,
  );
  return { ...next, revision: card.revision + 1, updated_at: at };
}

/** What a queued change does to the card held on this device; null once it is deleted. */
export function applyOp(card: Card | null, op: SyncOp): Card | null {
  switch (op.op) {
    case "card_create":
      return card ?? newCard(op.card_id, op.card, op.at);
    case "card_edit":
      return card === null ? null : withEdits(card, op.edits, op.at);
    case "card_delete":
      return null;
    case "grammar_answer":
      return card;
  }
}

/** The card as it is stored: signed links expire and are never kept. */
export const withoutLinks = (card: Card): Card => ({
  ...card,
  image_url: null,
  audio_uk_url: null,
  audio_us_url: null,
});

export function withStoredAudio(card: Card, userId: string, stored: AudioIndex): Card {
  const link = (accent: "uk" | "us") =>
    stored[audioKey(card.id, accent)] === undefined
      ? null
      : offlineAudioUrl(userId, card.id, accent);
  return { ...card, audio_uk_url: link("uk"), audio_us_url: link("us") };
}

/** Flashcards that are due, oldest first. Games and new-card limits need the server. */
export function reviewQueue(
  cards: readonly Card[],
  queued: ReadonlySet<string>,
  now: number,
): ReviewQueue {
  const due: { at: number; item: ReviewItem }[] = [];
  for (const card of cards) {
    if (card.state !== "active") {
      continue;
    }
    for (const held of card.memories) {
      const at = held.due_at === null ? Number.NaN : Date.parse(held.due_at);
      if (!held.enabled || !(at <= now) || queued.has(memoryKey(card.id, held.memory))) {
        continue;
      }
      const context = [...card.contexts].sort((a, b) =>
        b.created_at.localeCompare(a.created_at),
      )[0];
      due.push({
        at,
        item: {
          card_id: card.id,
          memory: held.memory,
          is_new: false,
          game: "flashcard",
          face: {
            headword: card.headword,
            pos: card.pos,
            ipa_uk: card.ipa_uk,
            ipa_us: card.ipa_us,
            meaning: card.meaning,
            sentence: context?.sentence ?? null,
            audio_uk_url: card.audio_uk_url,
            audio_us_url: card.audio_us_url,
            image_url: null,
            ai_fields: card.fields.filter((item) => item.source === "ai").map((item) => item.field),
          },
          choices: [],
          synonyms: [],
        },
      });
    }
  }
  due.sort((a, b) => a.at - b.at);
  return {
    items: due.slice(0, SESSION_SIZE).map((entry) => entry.item),
    new_count: 0,
    due_count: due.length,
    spread_days: 0,
    estimated_minutes: Math.ceil(due.length / CARDS_PER_MINUTE),
  };
}

const summary = (card: Card): CardSummary => ({
  id: card.id,
  headword: card.headword,
  pos: card.pos,
  meaning: card.meaning,
  state: card.state,
  stage: card.stage,
  needs_check: card.needs_check,
  memories: card.memories,
});

export function listPage(
  cards: readonly Card[],
  query: CardQuery,
  cursor: string | null,
): CardPage {
  const wanted = query.q?.trim().toLowerCase() ?? "";
  const found = cards
    .filter((card) => query.state === undefined || card.state === query.state)
    .filter((card) => query.needsCheck === undefined || card.needs_check === query.needsCheck)
    .filter((card) =>
      [card.headword, card.meaning.en, card.meaning.vi].some(
        (text) => text?.toLowerCase().includes(wanted) === true,
      ),
    )
    .sort((a, b) => b.created_at.localeCompare(a.created_at) || b.id.localeCompare(a.id));
  const from = Number(cursor ?? 0);
  const to = from + query.limit;
  return {
    items: found.slice(from, to).map(summary),
    next_cursor: to < found.length ? String(to) : null,
    has_more: to < found.length,
  };
}
