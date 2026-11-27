import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";

import "../../test/idb";
import { DEFAULT_ME, FakeGateway } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";
import { ATTEMPT_ID, questionId } from "../../test/fake-practice";
import { applyServer, readAnswers, setAnswer } from "../room/store/answers";
import { writeLease } from "../room/store/lease";
import { roomDb } from "../room/store/db";

const USER = DEFAULT_ME.id;
const TS = "2026-11-27T10:00:00Z";

test("f13_r02_logout_warns_when_answers_are_not_synced", async () => {
  const user = userEvent.setup();
  const gateway = new FakeGateway({ signedIn: true });
  for (const n of [1, 2, 3]) {
    await setAnswer(USER, ATTEMPT_ID, questionId(n), `a${String(n)}`, TS);
  }
  writeLease(USER, ATTEMPT_ID, "tab-token");
  renderApp({ gateway, path: "/account" });
  const signOut = await screen.findByRole("button", { name: "Sign out" });

  await user.click(signOut);
  const dialog = await screen.findByRole("dialog", { name: "Some answers are not synced yet" });
  expect(dialog).toHaveTextContent("3 answers are not synced yet. Sign out anyway?");
  expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  expect(gateway.count("POST /api/v1/auth/logout")).toBe(0);
  expect(gateway.signedIn).toBe(true);
  expect(Object.keys(await readAnswers(USER, ATTEMPT_ID))).toHaveLength(3);

  await user.click(screen.getByRole("button", { name: "Sign out" }));
  await user.click(await screen.findByRole("button", { name: "Sign out anyway" }));
  await waitFor(() => {
    expect(gateway.count("POST /api/v1/auth/logout")).toBe(1);
  });
  await waitFor(async () => {
    expect(await readAnswers(USER, ATTEMPT_ID)).toEqual({});
  });
  expect(sessionStorage.getItem(`learn-ielts:lease:${USER}:${ATTEMPT_ID}`)).toBeNull();
  expect(await roomDb.list("ops", `o|${USER}|`)).toEqual([]);
});

test("logout without unsent answers needs no question", async () => {
  const user = userEvent.setup();
  const gateway = new FakeGateway({ signedIn: true });
  await applyServer(USER, ATTEMPT_ID, [{ question_id: questionId(1), value: "x", seq: 1 }]);
  renderApp({ gateway, path: "/account" });
  await user.click(await screen.findByRole("button", { name: "Sign out" }));
  await waitFor(() => {
    expect(gateway.count("POST /api/v1/auth/logout")).toBe(1);
  });
  expect(screen.queryByRole("dialog")).toBeNull();
});
