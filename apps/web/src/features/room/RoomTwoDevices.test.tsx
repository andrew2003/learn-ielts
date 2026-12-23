import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, onTestFinished, test } from "vitest";

import "../../test/idb";
import { mixedTest, questionId } from "../../test/fake-practice";
import { ATTEMPT_ID, USER, openRoom, setVisibility, until } from "../../test/room-harness";
import { readAnswers } from "./store/answers";

const input = (n: number) =>
  screen.getByRole("textbox", { name: new RegExp(`^Question ${String(n)}\\b`) });

function pagehide(persisted: boolean): void {
  const event = new Event("pagehide");
  Object.defineProperty(event, "persisted", { value: persisted });
  window.dispatchEvent(event);
}

describe("interruption label", () => {
  test("f02_r09_interrupted_label_after_a_pause", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 600_000, interruptLimit: 2 });
    await screen.findByRole("heading", { name: "Part 1" });
    expect(screen.queryByText("Interrupted")).toBeNull();
    const record = rig.gateway.practice.attempt();
    record.flags = ["INTERRUPTED"];
    record.interruptions = { count: 1, total_ms: 40_000 };
    setVisibility("hidden");
    setVisibility("visible");
    expect(await screen.findByText("Interrupted")).toBeVisible();
    expect(screen.getByText("1 of 2 pauses used")).toBeVisible();
    rig.unmount();
    openRoom({ gateway: rig.gateway, state: "listening" });
    await screen.findByRole("heading", { name: "Part 1" });
    expect(await screen.findByText("Interrupted")).toBeVisible();
  });

  test("f02_r09_pause_limit_line", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 600_000, interruptLimit: 2 });
    await screen.findByRole("heading", { name: "Part 1" });
    const record = rig.gateway.practice.attempt();
    record.flags = ["SOMETHING_NEW"];
    setVisibility("hidden");
    setVisibility("visible");
    await until(() => rig.gateway.calls.some((c) => c.path.endsWith("/heartbeat")));
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(screen.queryByText(/Pause limit reached/)).toBeNull();
    expect(screen.queryByText("Interrupted")).toBeNull();
    record.flags = ["INTERRUPTED", "INTERRUPT_LIMIT_EXCEEDED"];
    record.interruptions = { count: 2, total_ms: 600_000 };
    setVisibility("hidden");
    setVisibility("visible");
    expect(await screen.findByText(/Pause limit reached/)).toBeVisible();
  });
});

describe("leave on page close", () => {
  const leaves = (rig: ReturnType<typeof openRoom>) =>
    rig.gateway.calls.filter((c) => c.path.endsWith("/leave"));

  test("f02_r20_pagehide_sends_leave_with_keepalive", async () => {
    const asked: { url: string; keepalive: boolean | undefined }[] = [];
    const Original = globalThis.Request;
    globalThis.Request = class extends Original {
      constructor(input: RequestInfo | URL, init?: RequestInit) {
        super(input, init);
        asked.push({ url: this.url, keepalive: init?.keepalive });
      }
    };
    onTestFinished(() => {
      globalThis.Request = Original;
    });
    const rig = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    pagehide(true);
    setVisibility("hidden");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(leaves(rig)).toHaveLength(0);
    pagehide(false);
    await until(() => leaves(rig).length === 1);
    expect(leaves(rig)).toHaveLength(1);
    const call = leaves(rig)[0];
    expect(asked.find((request) => request.url.endsWith("/leave"))?.keepalive).toBe(true);
    expect(call?.headers.get("X-Requested-With")).toBe("ielts-web");
    expect(rig.gateway.practice.attempt().leaves).toBe(1);
  });

  test("f02_r20_pagehide_in_the_sound_check_and_when_lost_sends_nothing", async () => {
    const sound = openRoom({ state: "sound_check" });
    await screen.findByText("Sound check");
    pagehide(false);
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(leaves(sound)).toHaveLength(0);
    sound.unmount();
  });

  test("f02_r20_pagehide_of_a_lost_room_sends_nothing", async () => {
    const rig = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    rig.gateway.practice.claimElsewhere();
    fireEvent.change(input(1), { target: { value: "one" } });
    // Close the page in the same moment the lost room appears.
    let closed = false;
    const observer = new MutationObserver(() => {
      if (!closed && document.body.textContent.includes("Another tab or device took over")) {
        closed = true;
        pagehide(false);
      }
    });
    observer.observe(document.body, { childList: true, subtree: true, characterData: true });
    onTestFinished(() => {
      observer.disconnect();
    });
    setVisibility("hidden");
    await screen.findByRole("heading", { name: /Another tab or device took over/ });
    await until(() => closed);
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(leaves(rig)).toHaveLength(0);
  });
});

describe("second device", () => {
  test("f02_r10_second_device_takes_over_without_losing_unsent_answers", async () => {
    const user = userEvent.setup();
    const rig = openRoom({ state: "listening", remainingMs: 600_000 });
    await screen.findByRole("heading", { name: "Part 1" });
    fireEvent.change(input(5), { target: { value: "five" } });
    fireEvent.blur(input(5));
    await until(() => rig.gateway.practice.attempt().stored.length === 1);
    // A loses the network and types 6 and 7.
    rig.gateway.offline = true;
    fireEvent.change(input(6), { target: { value: "six on A" } });
    fireEvent.change(input(7), { target: { value: "seven on A" } });
    fireEvent.blur(input(7));
    await waitFor(async () => {
      expect(await readAnswers(USER, ATTEMPT_ID)).toMatchObject({
        [questionId(6)]: "six on A",
        [questionId(7)]: "seven on A",
      });
    });
    // B presses Continue here and writes a newer 6.
    rig.gateway.practice.claimElsewhere();
    rig.gateway.practice.serverSet(questionId(6), "six on B", 50);
    rig.gateway.offline = false;
    setVisibility("hidden");
    await screen.findByRole("heading", { name: /Another tab or device took over/ });
    expect(input(6)).toHaveAttribute("readonly");
    expect(input(7)).toHaveValue("seven on A");
    await user.click(screen.getByRole("button", { name: "Send my answers and leave" }));
    await until(() => rig.router.state.location.pathname === "/library");
    const sync = rig.gateway.calls.filter((c) => c.path === "/api/v1/sync/attempts");
    expect(sync).toHaveLength(1);
    const body = sync[0]?.body as { items: { ops: { question_id: string }[] }[] };
    expect(body.items[0]?.ops.map((op) => op.question_id).sort()).toEqual(
      [questionId(6), questionId(7)].sort(),
    );
    expect(rig.gateway.practice.valueOf(questionId(7))).toBe("seven on A");
    // The server's STALE rule keeps B's newer 6.
    expect(rig.gateway.practice.valueOf(questionId(6))).toBe("six on B");
  });
});

describe("choice answers offline", () => {
  test("f02_r10_choice_answers_survive_offline_and_a_closed_tab", async () => {
    const user = userEvent.setup();
    const { questions, groups } = mixedTest();
    const rig = openRoom({ state: "listening", remainingMs: 600_000, questions, groups });
    await screen.findByRole("heading", { name: "Part 1" });
    await new Promise((resolve) => setTimeout(resolve, 150));
    rig.gateway.offline = true;
    await user.click(screen.getByRole("radio", { name: /B Choice/ }));
    const block = screen.getByRole("group", { name: /Questions 5 to 6/ });
    await user.click(within(block).getByRole("checkbox", { name: /^D Choice/ }));
    await user.click(within(block).getByRole("checkbox", { name: /^A Choice/ }));
    await user.selectOptions(screen.getByRole("combobox", { name: /Question 7/ }), "C");
    await user.selectOptions(screen.getByRole("combobox", { name: /Question 10/ }), "D");
    await waitFor(async () => {
      expect(await readAnswers(USER, ATTEMPT_ID)).toMatchObject({
        [questionId(4)]: "B",
        [questionId(5)]: ["A"],
        [questionId(6)]: ["D"],
        [questionId(7)]: "C",
        [questionId(10)]: "D",
      });
    });
    rig.unmount();
    sessionStorage.clear();
    rig.gateway.offline = false;
    openRoom({ gateway: rig.gateway, state: "listening", token: null });
    await user.click(await screen.findByRole("button", { name: "Continue here" }));
    await screen.findByRole("heading", { name: "Part 1" });
    await waitFor(() => {
      expect(screen.getByRole("radio", { name: /B Choice/ })).toBeChecked();
      expect(screen.getByRole("combobox", { name: /Question 10/ })).toHaveValue("D");
    });
    await until(() => rig.gateway.practice.valueOf(questionId(10)) === "D");
    const stored = rig.gateway.practice.attempt().stored;
    expect(new Set(stored.map((op) => op.question_id)).size).toBe(5);
    expect(new Set(stored.map((op) => op.op_id)).size).toBe(stored.length);
    expect(rig.gateway.practice.valueOf(questionId(5))).toEqual(["A"]);
  });
});
