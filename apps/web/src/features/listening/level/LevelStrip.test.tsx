import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, test, vi } from "vitest";

import { violationsIn } from "../../../test/a11y";
import { FakeGateway } from "../../../test/fake-gateway";
import { renderApp } from "../../../test/render-app";
import { setViewport } from "../../../test/viewport";
import { i18n } from "../../../i18n/setup";

const en = i18n.getFixedT("en", "listening");
const enApp = i18n.getFixedT("en", "app");

const open = (gateway: FakeGateway, theme?: "dark") =>
  renderApp({
    gateway,
    path: "/listening/learn",
    language: "en",
    ...(theme === undefined ? {} : { theme }),
  });
const signedIn = () => new FakeGateway({ signedIn: true });
const strip = () => screen.findByRole("region", { name: en("level.title") });
const PLACEMENT = "POST /api/v1/listening/placement";

async function openCheck(user: ReturnType<typeof userEvent.setup>, label = en("level.find")) {
  await user.click(await within(await strip()).findByRole("button", { name: label }));
  return screen.findByRole("dialog");
}

async function answer(
  user: ReturnType<typeof userEvent.setup>,
  dialog: HTMLElement,
  results: ("yes" | "partly" | "no")[],
) {
  for (const [at, result] of results.entries()) {
    const group = within(dialog).getByRole("group", {
      name: en(`level.statement.${String(at + 1)}`),
    });
    await user.click(within(group).getByRole("radio", { name: en(`level.result.${result}`) }));
  }
}

afterEach(() => {
  // The query library stays offline until it hears otherwise, and only listens while mounted.
  window.dispatchEvent(new Event("online"));
  cleanup();
  vi.restoreAllMocks();
});

describe("level strip", () => {
  test("f10_r01_level_strip_shows_default_and_placed", async () => {
    open(signedIn());
    expect(await within(await strip()).findByText(en("level.prompt"))).toBeInTheDocument();
    for (const [level, reason] of [
      [3, "PLACED"],
      [1, "SKIPPED"],
    ] as const) {
      cleanup();
      const gateway = signedIn();
      gateway.learning.level = { level, open_part: 1, reason, placed_at: "2026-12-14T09:30:00Z" };
      open(gateway);
      const region = await strip();
      expect(await within(region).findByText(en("level.yours", { level }))).toBeInTheDocument();
      expect(within(region).getByRole("button", { name: en("level.redo") })).toBeInTheDocument();
    }
  });

  test("f10_r01_skip_is_as_easy_as_save", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    open(gateway);
    let dialog = await openCheck(user);
    const skip = within(dialog).getByRole("button", { name: en("level.skip") });
    const save = within(dialog).getByRole("button", { name: en("level.save") });
    expect(skip.className).toBe(save.className);
    expect(skip).toBeEnabled();
    expect(skip).not.toHaveAttribute("aria-disabled");
    expect(save).toHaveAttribute("aria-disabled", "true");
    await user.click(save);
    expect(within(dialog).getByText(en("level.needAll"))).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(gateway.count(PLACEMENT)).toBe(0);

    dialog = await openCheck(user);
    await user.click(within(dialog).getByRole("button", { name: en("level.skip") }));
    expect(
      await within(await strip()).findByText(en("level.yours", { level: 1 })),
    ).toBeInTheDocument();
    expect(gateway.learning.placements).toEqual([{ skip: true }]);
    expect(screen.getByText(en("level.saved", { level: 1 }))).toBeInTheDocument();

    dialog = await openCheck(user, en("level.redo"));
    await answer(user, dialog, ["yes", "yes", "no"]);
    const ready = within(dialog).getByRole("button", { name: en("level.save") });
    expect(ready).not.toHaveAttribute("aria-disabled");
    await user.click(ready);
    expect(
      await within(await strip()).findByText(en("level.yours", { level: 3 })),
    ).toBeInTheDocument();
    expect(gateway.learning.placements[1]).toEqual({
      answers: [
        { step: 1, result: "yes" },
        { step: 2, result: "yes" },
        { step: 3, result: "no" },
      ],
    });
  });

  test("f10_r01_level_check_failure_keeps_the_answers", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.learning.fail("placeListeningLevel", { status: 503, code: "UNAVAILABLE" });
    open(gateway);
    const dialog = await openCheck(user);
    await answer(user, dialog, ["yes", "partly", "no"]);
    const suggested = gateway.count("GET /api/v1/listening/suggested");
    await user.click(within(dialog).getByRole("button", { name: en("level.save") }));
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
    expect(within(dialog).getAllByRole("radio", { checked: true })).toHaveLength(3);
    await user.click(within(dialog).getByRole("button", { name: en("level.save") }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const keys = gateway.calls
      .filter((call) => `${call.method} ${call.path}` === PLACEMENT)
      .map((call) => call.key);
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBe(keys[1]);
    await waitFor(() => {
      expect(gateway.count("GET /api/v1/listening/suggested")).toBe(suggested + 1);
    });
  });

  test("f13_r08_level_strip_says_when_offline", async () => {
    open(signedIn());
    await within(await strip()).findByRole("button", { name: en("level.find") });
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    window.dispatchEvent(new Event("offline"));
    expect(await within(await strip()).findByText(en("level.offline"))).toBeInTheDocument();
  });

  test("f13_r08_offline_texts_of_the_learn_tab_are_inline_not_banners", async () => {
    const user = userEvent.setup();
    open(signedIn());
    const card = await screen.findByRole("region", { name: en("suggested.title") });
    await within(card).findByText(en("suggested.level", { level: 1 }));
    await within(await strip()).findByRole("button", { name: en("level.find") });
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    window.dispatchEvent(new Event("offline"));
    const banners = () => document.querySelectorAll('[data-state="offline"]');
    const inline = async (place: HTMLElement, text: string) => {
      const found = await within(place).findByText(text);
      expect(found.closest('[data-state="offline"]')).toBeNull();
    };
    await inline(await strip(), en("level.offline"));
    await inline(card, en("suggested.offline"));
    expect(banners()).toHaveLength(1);
    const dialog = await openCheck(user);
    await inline(dialog, en("level.offline"));
    expect(banners()).toHaveLength(1);
  });

  test("f13_r08_level_states_keyboard_and_axe", async () => {
    setViewport(360);
    const user = userEvent.setup();
    const slow = signedIn();
    slow.delayNext("GET /api/v1/listening/level", 400);
    open(slow);
    expect(await within(await strip()).findByText(en("level.loading"))).toBeInTheDocument();
    cleanup();

    const broken = signedIn();
    broken.learning.fail("getListeningLevel", { status: 500, code: "INTERNAL" });
    open(broken);
    expect(await within(await strip()).findByText(enApp("states.systemTitle"))).toBeInTheDocument();
    await user.click(within(await strip()).getByRole("button", { name: enApp("states.retry") }));
    const find = await within(await strip()).findByRole("button", { name: en("level.find") });
    cleanup();

    const view = open(signedIn(), "dark");
    const button = await within(await strip()).findByRole("button", { name: en("level.find") });
    expect(find).not.toBe(button);
    expect(await violationsIn(view.container)).toEqual([]);
    button.focus();
    await user.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog");
    expect(await violationsIn(dialog)).toEqual([]);
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    window.dispatchEvent(new Event("offline"));
    expect(await within(dialog).findByText(en("level.offline"))).toBeInTheDocument();
  });
});
