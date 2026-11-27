import { fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test, vi } from "vitest";

import "../../test/idb";
import { questionId } from "../../test/fake-practice";
import { FakeGateway, DEFAULT_ME } from "../../test/fake-gateway";
import {
  ATTEMPT_ID,
  TOKEN,
  USER,
  leaseKey,
  openRoom,
  setVisibility,
  until,
} from "../../test/room-harness";
import { readAnswers } from "./store/answers";

const input = (n: number) =>
  screen.getByRole("textbox", { name: new RegExp(`^Question ${String(n)}\\b`) });

describe("room persistence", () => {
  test("f13_r03_ten_answers_survive_offline_and_a_closed_tab", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "listening", remainingMs: 1_800_000, audioPosMs: 0 });
    await screen.findByRole("heading", { name: "Part 1" });
    for (let n = 1; n <= 5; n += 1) {
      fireEvent.change(input(n), { target: { value: `answer ${String(n)}` } });
      fireEvent.blur(input(n));
    }
    await until(() => rig.gateway.practice.attempt().stored.length === 5);
    expect(rig.gateway.practice.attempt().stored).toHaveLength(5);

    rig.gateway.offline = true;
    for (let n = 6; n <= 10; n += 1) {
      fireEvent.change(input(n), { target: { value: `answer ${String(n)}` } });
    }
    fireEvent.blur(input(8));
    expect(rig.gateway.practice.attempt().stored).toHaveLength(5);

    rig.unmount();
    sessionStorage.clear();
    rig.gateway.offline = false;
    await waitFor(async () => {
      expect(await readAnswers(USER, ATTEMPT_ID)).toMatchObject({ [questionId(10)]: "answer 10" });
    });

    openRoom({ gateway: rig.gateway, state: "listening", token: null });
    await user.click(await screen.findByRole("button", { name: "Continue here" }));
    await screen.findByRole("heading", { name: "Part 1" });
    for (let n = 1; n <= 10; n += 1) {
      await waitFor(() => {
        expect(input(n)).toHaveValue(`answer ${String(n)}`);
      });
    }
    await until(() => rig.gateway.practice.attempt().stored.length === 10);
    const stored = rig.gateway.practice.attempt().stored;
    expect(stored).toHaveLength(10);
    expect(new Set(stored.map((op) => op.question_id)).size).toBe(10);
    expect(new Set(stored.map((op) => op.op_id)).size).toBe(10);
  });

  test("f13_r03_reload_of_the_same_tab_needs_no_claim", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    fireEvent.change(input(1), { target: { value: "kept" } });
    await until(() => rig.gateway.practice.attempt().stored.length === 1);
    expect(sessionStorage.getItem(leaseKey())).toBe(TOKEN);
    rig.unmount();
    const before = rig.gateway.calls.length;
    openRoom({ gateway: rig.gateway, state: "listening" });
    await screen.findByRole("heading", { name: "Part 1" });
    await waitFor(() => {
      expect(input(1)).toHaveValue("kept");
    });
    expect(rig.gateway.calls.slice(before).some((c) => c.path.endsWith("/claim"))).toBe(false);
    expect(rig.gateway.practice.attempt().claims).toBe(0);
  });
});

describe("room sync outcomes", () => {
  test("f02_r10_lease_lost_makes_the_room_read_only_and_keeps_unsent_answers", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    rig.gateway.practice.claimElsewhere();
    fireEvent.change(input(1), { target: { value: "one" } });
    fireEvent.change(input(2), { target: { value: "two" } });
    setVisibility("hidden");
    await screen.findByRole("heading", { name: /Another tab or device took over/ });
    expect(input(1)).toHaveAttribute("readonly");
    expect(rig.gateway.practice.attempt().stored).toHaveLength(0);
    await waitFor(async () => {
      expect(await readAnswers(USER, ATTEMPT_ID)).toMatchObject({
        [questionId(1)]: "one",
        [questionId(2)]: "two",
      });
    });
    await user.click(screen.getByRole("button", { name: "Send my answers and leave" }));
    await until(() => rig.router.state.location.pathname === "/library");
    const sync = rig.gateway.calls.filter((c) => c.path === "/api/v1/sync/attempts");
    expect(sync).toHaveLength(1);
    const body = sync[0]?.body as { items: { ops: { question_id: string }[] }[] };
    expect(body.items[0]?.ops.map((op) => op.question_id).sort()).toEqual(
      [questionId(1), questionId(2)].sort(),
    );
    expect(rig.gateway.practice.valueOf(questionId(1))).toBe("one");
  });

  test("f02_r10_continue_here_after_a_lost_lease_sends_with_the_new_token", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    rig.gateway.practice.claimElsewhere();
    fireEvent.change(input(1), { target: { value: "one" } });
    fireEvent.change(input(2), { target: { value: "two" } });
    setVisibility("hidden");
    await user.click(await screen.findByRole("button", { name: "Continue here" }));
    await until(() => rig.gateway.practice.attempt().stored.length === 2);
    expect(rig.gateway.practice.attempt().stored).toHaveLength(2);
    expect(input(1)).not.toHaveAttribute("readonly");
    expect(rig.gateway.practice.attempt().claims).toBe(1);
  });

  test("f02_r10_already_submitted_closes_the_room", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    rig.gateway.practice.setState("submitted");
    fireEvent.change(input(1), { target: { value: "late" } });
    setVisibility("hidden");
    await screen.findByRole("heading", { name: "Time is up or the exam was submitted." });
    expect(screen.queryAllByRole("textbox")).toHaveLength(0);
    const patches = () => rig.gateway.calls.filter((c) => c.method === "PATCH").length;
    const before = patches();
    setVisibility("visible");
    setVisibility("hidden");
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(patches()).toBe(before);
    expect(rig.gateway.practice.attempt().aside).toHaveLength(1);
  });

  test("f13_r01_stale_reply_changes_the_shown_value_and_says_so", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    rig.gateway.practice.serverSet(questionId(1), "from B", 50);
    fireEvent.change(input(1), { target: { value: "mine" } });
    setVisibility("hidden");
    await waitFor(() => {
      expect(input(1)).toHaveValue("from B");
    });
    const live = screen
      .getAllByRole("status")
      .find((el) => el.getAttribute("aria-live") === "polite");
    await waitFor(() => {
      expect(live).toHaveTextContent("Answers were updated from another device.");
    });
  });

  test("f13_r05_user_b_never_sees_user_a_local_answers", async () => {
    const first = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    fireEvent.change(input(1), { target: { value: "secret of A" } });
    await until(() => first.gateway.practice.attempt().stored.length === 1);
    first.unmount();
    const other = "0192f3c0-0000-7000-8000-0000000000b2";
    const gateway = new FakeGateway({ signedIn: true, me: { ...DEFAULT_ME, id: other } });
    gateway.practice.seed({ owner: USER, state: "listening", id: ATTEMPT_ID });
    openRoom({ gateway });
    expect(await screen.findByText(/not found|does not exist|Page not found/i)).toBeInTheDocument();
    expect(screen.queryAllByRole("textbox")).toHaveLength(0);
    const { roomDb } = await import("./store/db");
    expect(JSON.stringify(await roomDb.list("ops", `a|${other}|`))).not.toContain("secret");
    expect(JSON.stringify(await roomDb.list("ops", `o|${other}|`))).not.toContain("secret");
  });

  test("f13_r05_room_works_without_indexeddb", async () => {
    vi.stubGlobal("indexedDB", {
      open: () => {
        throw new Error("blocked");
      },
    });
    try {
      const rig = openRoom({ state: "listening", remainingMs: 600_000 });
      await screen.findByRole("heading", { name: "Part 1" });
      fireEvent.change(input(1), { target: { value: "memory only" } });
      setVisibility("hidden");
      await until(() => rig.gateway.practice.attempt().stored.length === 1);
      expect(rig.gateway.practice.valueOf(questionId(1))).toBe("memory only");
      expect(
        await screen.findByText(
          "Your answers are only kept in this tab. Keep it open until they are synced.",
        ),
      ).toBeInTheDocument();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
