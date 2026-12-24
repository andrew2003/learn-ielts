import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import "../../test/idb";
import { uuidv7 } from "../../api/uuid";
import { i18n } from "../../i18n/setup";
import { violationsIn } from "../../test/a11y";
import { installFakeAudio } from "../../test/fake-audio";
import { FakeGateway } from "../../test/fake-gateway";
import { makeError, makePattern } from "../../test/fake-learning";
import { makeOfflineExercise, makeTopic } from "../../test/fake-sync";
import { cardId } from "../../test/fake-vocabulary";
import {
  USER,
  audioLink,
  clientFor,
  downloaded,
  dueCard,
  fakeAudioFiles,
  goOffline,
  goOnline,
} from "../../test/offline-harness";
import { renderApp } from "../../test/render-app";
import { ATTEMPT_ID, questionId } from "../../test/fake-practice";
import { setAnswer } from "../room/store/answers";
import { markExam } from "./store";
import { appendReview, readOutbox, resetOutbox, waitingCount } from "../vocab/outbox";
import { downloadPack } from "./download";
import { resetOfflineEnv } from "./env";
import { readCard, readCards, readConflicts, readPack, readQueue, savedMe } from "./store";

const t = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "offline")(key, values);
const other = (ns: string, key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", ns)(key, values);

let gateway: FakeGateway;

const pattern = makePattern(1);

beforeEach(() => {
  resetOutbox();
  fakeAudioFiles();
  installFakeAudio();
  gateway = new FakeGateway({ signedIn: true });
  gateway.vocabulary.cards = [dueCard(1, { audio_uk_url: audioLink(1) }), dueCard(2), dueCard(3)];
  gateway.sync.grammar = [
    makeTopic("GR-1-01", [
      makeOfflineExercise(1),
      makeOfflineExercise(2, { accepted: ["is"], text: "It ___ cold." }),
    ]),
  ];
  gateway.sync.errors = [
    { pattern, items: [makeError(1, pattern.id)], next_cursor: null, has_more: false },
  ];
});

afterEach(() => {
  resetOfflineEnv();
  vi.restoreAllMocks();
});

test("f13_r02_the_downloaded_cards_are_reviewed_offline", async () => {
  const user = userEvent.setup();
  const audio = installFakeAudio();
  await downloaded(gateway);
  goOffline(gateway);
  const calls = gateway.calls.length;

  renderApp({ gateway, path: "/vocabulary/review" });

  const card = async (word: string) => {
    expect(await screen.findByRole("heading", { name: word })).toBeVisible();
    await user.click(screen.getByRole("button", { name: other("vocab", "session.show") }));
    await user.click(screen.getByRole("button", { name: other("vocab", "rating.good") }));
  };
  expect(await screen.findByRole("heading", { name: "word1" })).toBeVisible();
  await user.click(screen.getByRole("button", { name: other("vocab", "session.show") }));
  await waitFor(() => {
    expect(audio.elements.some((element) => element.src.startsWith("blob:"))).toBe(true);
  });
  // The server computes when a card is next due, so offline it is not shown.
  expect(screen.getByRole("button", { name: other("vocab", "rating.good") })).toHaveTextContent(
    other("vocab", "rating.good"),
    { normalizeWhitespace: true },
  );
  expect(screen.queryByText(/in \d+ /)).toBeNull();
  await user.click(screen.getByRole("button", { name: other("vocab", "rating.good") }));
  await card("word2");
  await card("word3");

  expect(await screen.findByRole("heading", { name: other("vocab", "end.title") })).toBeVisible();
  expect(readOutbox(USER)).toHaveLength(3);
  expect(gateway.calls.length).toBe(calls);
});

test("f13_r05_opening_offline_uses_the_saved_learner", async () => {
  await downloaded(gateway);
  goOffline(gateway);

  const view = renderApp({ gateway, path: "/vocabulary/words" });
  expect(await screen.findByRole("link", { name: "word2" })).toBeVisible();
  expect(screen.queryByRole("heading", { name: other("auth", "title") })).toBeNull();
  view.unmount();

  const user = userEvent.setup();
  const second = renderApp({ gateway, path: "/vocabulary/words" });
  await user.click(await screen.findByRole("link", { name: "word2" }));
  expect(await screen.findByRole("heading", { level: 1, name: "word2" })).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: other("vocab", "card.edit", { field: "Note" }) }),
  );
  await user.type(screen.getByRole("textbox", { name: "Note" }), "offline note");
  await user.click(screen.getByRole("button", { name: other("vocab", "card.save") }));
  await waitFor(() => {
    expect(screen.queryByRole("textbox", { name: "Note" })).toBeNull();
  });
  expect(screen.getByText("offline note")).toBeVisible();
  expect(await readQueue(USER)).toHaveLength(1);
  second.unmount();

  goOnline(gateway);
  gateway.signedIn = false;
  gateway.accessValid = false;
  gateway.refreshValid = false;
  gateway.sync.examOpen = true;
  renderApp({ gateway, path: "/vocabulary/words" });
  expect(await screen.findByLabelText(other("auth", "emailLabel"))).toBeVisible();
  await waitFor(async () => {
    expect(await readCards(USER)).toEqual([]);
  });
  expect(await readPack(USER)).toBeNull();
  expect(await savedMe()).toBeNull();
  expect(await readQueue(USER)).toHaveLength(1);
});

test("f13_r02_offline_grammar_grades_and_queues_each_answer", async () => {
  const user = userEvent.setup();
  await downloaded(gateway);
  goOffline(gateway);

  renderApp({ gateway, path: "/grammar/topics" });
  await user.click(await screen.findByRole("link", { name: "Topic GR-1-01" }));
  expect(await screen.findByText("Add -s after he, she and it.")).toBeVisible();
  expect(screen.getByText("She walks.")).toBeVisible();
  expect(screen.queryByText(/walks$/, { selector: ".grammar-result p" })).toBeNull();
  expect(screen.queryByRole("button", { name: other("grammar", "report.open") })).toBeNull();

  await user.type(screen.getByRole("textbox"), "walks");
  await user.click(screen.getByRole("button", { name: other("grammar", "exercise.check") }));
  expect(await screen.findByText(other("grammar", "exercise.correct"))).toBeVisible();
  await waitFor(async () => {
    expect(await readQueue(USER)).toHaveLength(1);
  });
  await user.click(screen.getByRole("button", { name: other("grammar", "lesson.next") }));
  await user.type(screen.getByRole("textbox"), "are");
  await user.click(screen.getByRole("button", { name: other("grammar", "exercise.check") }));
  expect(await screen.findByText(other("grammar", "exercise.notQuite"))).toBeVisible();
  const queue = await readQueue(USER);
  expect(queue.map((entry) => entry.op.op)).toEqual(["grammar_answer", "grammar_answer"]);
  expect(
    await screen.findByText(other("app", "states.offlinePending", { count: 2 })),
  ).toBeVisible();

  goOnline(gateway);
  await waitFor(() => {
    expect(gateway.sync.grammarAnswers).toHaveLength(2);
  });
  await waitFor(async () => {
    expect(await readQueue(USER)).toEqual([]);
  });
});

test("f13_r02_offline_today_lists_the_downloaded_topics", async () => {
  await downloaded(gateway);
  goOffline(gateway);
  renderApp({ gateway, path: "/grammar/today" });
  expect(await screen.findByRole("link", { name: "Topic GR-1-01" })).toBeVisible();
});

test("f13_r02_offline_error_book_is_read_only", async () => {
  const user = userEvent.setup();
  await downloaded(gateway);
  goOffline(gateway);
  renderApp({ gateway, path: "/error-book/all" });
  await user.click(await screen.findByRole("link", { name: other("errors", "details") }));
  const list = await screen.findByRole("list", { name: other("errors", "detail.timeline") });
  expect(
    within(list).getByRole("button", { name: other("errors", "detail.change") }),
  ).toBeDisabled();
});

test("f13_r02_nothing_downloaded_says_to_download_while_online", async () => {
  await clientFor(gateway).getMe();
  goOffline(gateway);
  for (const path of [
    "/vocabulary/words",
    "/grammar/topics",
    "/grammar/lesson/GR-1-01",
    "/error-book/all",
  ]) {
    const view = renderApp({ gateway, path });
    expect(await screen.findByText(other("app", "states.notDownloaded"))).toBeVisible();
    view.unmount();
  }
});

test("f13_r02_exam_open_locks_local_study", async () => {
  await downloaded(gateway);
  await markExam(USER, ATTEMPT_ID, Date.now() + 60_000);
  goOffline(gateway);
  for (const path of [
    "/vocabulary/review",
    "/vocabulary/words",
    `/vocabulary/words/${cardId(1)}`,
    "/grammar/topics",
    "/grammar/lesson/GR-1-01",
    "/error-book/all",
  ]) {
    const view = renderApp({ gateway, path });
    const locked = path.startsWith("/vocabulary")
      ? other("vocab", "lock.title")
      : other("api", "error.EXAM_IN_PROGRESS");
    expect(await screen.findByText(locked), path).toBeVisible();
    for (const secret of [/word1/, /meaning 1/, /walks/, /Add -s/, /SPELLING/]) {
      expect(view.container.textContent, path).not.toMatch(secret);
    }
    view.unmount();
  }
});

test("f13_r02_the_room_keeps_the_deadline_of_an_open_exam", async () => {
  const api = await downloaded(gateway);
  await markExam(USER, ATTEMPT_ID, Date.now() - 1);
  goOffline(gateway);
  await expect(api.getReviewQueue(false)).resolves.toMatchObject({ due_count: 3 });
});

test("f13_r12_waiting_count_and_persist_refused", async () => {
  const user = userEvent.setup();
  Object.defineProperty(navigator, "storage", {
    configurable: true,
    value: { persist: () => Promise.resolve(false) },
  });
  await setAnswer(USER, ATTEMPT_ID, questionId(1), "a", "2026-11-27T10:00:00Z");
  renderApp({ gateway, path: "/settings" });

  await user.click(await screen.findByRole("button", { name: t("download.first") }));
  expect(await screen.findByText(t("persist.refused"))).toBeVisible();
  expect(screen.getByText(t("info.cards", { count: 3 }))).toBeVisible();
  expect(screen.getByText(t("info.topics", { count: 1 }))).toBeVisible();
  expect(screen.getByText(t("info.patterns", { count: 1 }))).toBeVisible();

  goOffline(gateway);
  const api = clientFor(gateway);
  await api.createCard({ headword: "lantern" }, "key");
  expect(
    await screen.findByText(other("app", "states.offlinePending", { count: 2 })),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: t("download.again") })).toBeDisabled();

  gateway.sync.examOpen = true;
  goOnline(gateway);
  expect(await screen.findByText(t("waiting", { count: 2 }))).toBeVisible();
  gateway.sync.examOpen = false;
  await user.click(screen.getByRole("button", { name: t("sendNow") }));
  expect(await screen.findByText(t("waiting", { count: 1 }))).toBeVisible();
  expect(await readQueue(USER)).toEqual([]);
});

test("f13_r02_the_offline_section_states", async () => {
  const user = userEvent.setup();
  gateway.me = { ...gateway.me, locale: "vi" };
  const view = renderApp({ gateway, path: "/settings", language: "vi", theme: "dark" });
  const vi_ = (key: string) => i18n.getFixedT("vi", "offline")(key);
  const region = await screen.findByRole("region", { name: vi_("title") });
  expect(await within(region).findByText(vi_("info.none"))).toBeVisible();
  expect(await violationsIn(view.container)).toEqual([]);
  view.unmount();

  localStorage.clear();
  gateway.me = { ...gateway.me, locale: "en" };
  gateway.script("GET /api/v1/sync/pack", { status: 500, code: "INTERNAL" });
  renderApp({ gateway, path: "/settings" });
  const button = await screen.findByRole("button", { name: t("download.first") });
  button.focus();
  await user.keyboard("{Enter}");
  expect(await screen.findByText(t("download.failed"))).toBeVisible();
  gateway.script("GET /api/v1/sync/pack", "network");
  await user.click(screen.getByRole("button", { name: t("download.retry") }));
  expect(await screen.findByText(t("download.failed"))).toBeVisible();
  gateway.sync.examOpen = true;
  await user.click(screen.getByRole("button", { name: t("download.retry") }));
  expect(await screen.findByText(t("download.exam"))).toBeVisible();
  gateway.sync.examOpen = false;
  gateway.delayNext("GET /api/v1/sync/pack", 50);
  await user.click(screen.getByRole("button", { name: t("download.first") }));
  expect(await screen.findByText(t("download.working"))).toBeVisible();
  await user.click(await screen.findByRole("button", { name: t("delete.button") }));
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", { name: t("delete.confirm") }),
  );
  expect(await screen.findByText(t("info.none"))).toBeVisible();
  expect(await readCards(USER)).toEqual([]);
});

test("f13_r01_the_shell_asks_about_conflicts_and_the_section_settles_them", async () => {
  const user = userEvent.setup();
  const api = await downloaded(gateway);
  goOffline(gateway);
  await api.updateCard(
    cardId(2),
    [{ field: "meaning_en", base_revision: 2, value: "my meaning" }],
    "key",
  );
  gateway.sync.editElsewhere(cardId(2), "meaning_en", "their meaning");
  goOnline(gateway);

  renderApp({ gateway, path: "/vocabulary/today" });
  const question = await screen.findByRole("link", { name: t("shell.conflicts", { count: 1 }) });
  // Outside the content area the shell has no place for it and it drops below the menu.
  expect(screen.getByRole("main")).toContainElement(question);
  await user.click(question);
  const region = await screen.findByRole("region", { name: t("title") });
  expect(await within(region).findByText("my meaning")).toBeVisible();
  expect(within(region).getByText("their meaning")).toBeVisible();
  await user.click(within(region).getByRole("button", { name: t("conflict.useMine") }));
  await waitFor(async () => {
    expect(await readConflicts(USER)).toEqual([]);
  });
  expect(gateway.vocabulary.cards.find((card) => card.id === cardId(2))?.meaning.en).toBe(
    "my meaning",
  );
});

test("f13_r01_a_study_page_does_not_send_reviews_before_the_card_ops", async () => {
  const api = await downloaded(gateway);
  goOffline(gateway);
  await api.updateCard(
    cardId(2),
    [{ field: "meaning_en", base_revision: 2, value: "my meaning" }],
    "key",
  );
  appendReview(USER, {
    op_id: uuidv7(),
    card_id: cardId(2),
    memory: "read",
    game: "flashcard",
    rating: "good",
    elapsed_ms: 1000,
    reviewed_at: new Date().toISOString(),
  });
  goOnline(gateway);
  const down = { status: 503, code: "UNAVAILABLE" };
  gateway.script("POST /api/v1/sync/changes", down, down, down, down);

  renderApp({ gateway, path: "/vocabulary/words" });
  await screen.findByRole("link", { name: gateway.vocabulary.cards[0]?.headword ?? "" });
  await waitFor(() => {
    expect(gateway.count("POST /api/v1/sync/changes")).toBeGreaterThan(0);
  });

  expect(gateway.count("POST /api/v1/sync/reviews")).toBe(0);
  expect(readOutbox(USER)).toHaveLength(1);
});

test("f13_r01_reviews_sent_by_a_study_page_update_local_due_dates", async () => {
  await downloaded(gateway);
  appendReview(USER, {
    op_id: uuidv7(),
    card_id: cardId(2),
    memory: "read",
    game: "flashcard",
    rating: "good",
    elapsed_ms: 1000,
    reviewed_at: new Date().toISOString(),
  });
  gateway.vocabulary.syncStates = () => [
    { card_id: cardId(2), memory: "read", due_at: "2099-01-01T00:00:00Z" },
  ];

  renderApp({ gateway, path: "/vocabulary/words" });

  await waitFor(async () => {
    expect((await readCard(USER, cardId(2)))?.memories[0]?.due_at).toBe("2099-01-01T00:00:00Z");
  });
});

test("f13_r06_sign_out_warns_with_the_count_and_can_cancel", async () => {
  const user = userEvent.setup();
  const api = await downloaded(gateway);
  gateway.script("POST /api/v1/sync/changes", { status: 503, code: "UNAVAILABLE" });
  gateway.script("POST /api/v1/sync/changes", { status: 503, code: "UNAVAILABLE" });
  gateway.script("POST /api/v1/sync/changes", { status: 503, code: "UNAVAILABLE" });
  gateway.script("POST /api/v1/sync/changes", { status: 503, code: "UNAVAILABLE" });
  goOffline(gateway);
  await api.createCard({ headword: "lantern" }, "key");
  goOnline(gateway);
  await setAnswer(USER, ATTEMPT_ID, questionId(1), "a", "2026-11-27T10:00:00Z");

  renderApp({ gateway, path: "/account" });
  await user.click(await screen.findByRole("button", { name: "Sign out" }));
  const dialog = await screen.findByRole("dialog");
  expect(dialog).toHaveTextContent(t("logout.message", { count: 2 }));
  await user.click(
    within(dialog).getByRole("button", { name: other("room", "logoutWarning.cancel") }),
  );
  expect(gateway.count("POST /api/v1/auth/logout")).toBe(0);
  expect(await readQueue(USER)).toHaveLength(1);

  await user.click(screen.getByRole("button", { name: "Sign out" }));
  await user.click(
    await screen.findByRole("button", { name: other("room", "logoutWarning.confirm") }),
  );
  await waitFor(() => {
    expect(gateway.count("POST /api/v1/auth/logout")).toBe(1);
  });
  await waitFor(async () => {
    expect(await readQueue(USER)).toEqual([]);
  });
  await waitFor(async () => {
    expect(await readPack(USER)).toBeNull();
  });
  expect(await readCards(USER)).toEqual([]);
  expect(await savedMe()).toBeNull();
  expect(waitingCount(USER)).toBe(0);
});

test("f13_r06_learner_b_sees_and_sends_nothing_of_a", async () => {
  const api = await downloaded(gateway);
  goOffline(gateway);
  await api.createCard({ headword: "secret word of A" }, "key");
  goOnline(gateway);

  const second = "0192f3c0-0000-7000-8000-000000000002";
  gateway.me = { ...gateway.me, id: second, email: "b@example.test" };
  gateway.vocabulary.cards = [];
  renderApp({ gateway, path: "/vocabulary/words" });
  expect(await screen.findByText(other("vocab", "list.empty"))).toBeVisible();
  await waitFor(async () => {
    expect(await readCards(USER)).toEqual([]);
  });
  expect(await readPack(USER)).toBeNull();
  await waitFor(async () => {
    expect((await savedMe())?.id).toBe(second);
  });
  // A's queue waits for A; B never sends it.
  expect(await readQueue(USER)).toHaveLength(1);
  expect(gateway.sync.pushes).toEqual([]);

  const bApi = clientFor(gateway, second);
  await downloadPack(bApi, second);
  expect(await readCards(second)).toEqual([]);
  expect(gateway.sync.pushes).toEqual([]);
});
