import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, test } from "vitest";

import "../../test/idb";
import { violationsIn } from "../../test/a11y";
import { openRoom } from "../../test/room-harness";
import { setViewport } from "../../test/viewport";
import { VIEW_KEY } from "./view-settings";

beforeEach(() => {
  localStorage.clear();
});

const html = () => document.documentElement;

const open = async (options: Parameters<typeof openRoom>[0] = {}) => {
  const rig = openRoom({ state: "listening", remainingMs: 1_800_000, ...options });
  await screen.findByRole("heading", { name: "Part 1" });
  return rig;
};

describe("display menu of the room", () => {
  test("f02_r05_display_menu_text_size_and_contrast", async () => {
    const user = userEvent.setup();
    const rig = await open();
    expect(html().dataset["roomContrast"]).toBeUndefined();
    const before = html().dataset["fontScale"];
    await user.click(screen.getByRole("button", { name: "Display" }));
    await user.click(screen.getByRole("radio", { name: "130%" }));
    await user.click(screen.getByRole("radio", { name: "Yellow on black" }));
    expect(html().dataset["fontScale"]).toBe("130");
    expect(html().dataset["roomContrast"]).toBe("yb");
    expect(JSON.parse(localStorage.getItem(VIEW_KEY) ?? "null")).toEqual({
      size: 130,
      contrast: "yb",
    });

    rig.unmount();
    await open({ gateway: rig.gateway });
    await waitFor(() => {
      expect(html().dataset["fontScale"]).toBe("130");
    });
    expect(html().dataset["roomContrast"]).toBe("yb");
    await user.click(screen.getByRole("button", { name: "Display" }));
    expect(screen.getByRole("radio", { name: "130%" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Yellow on black" })).toBeChecked();

    await user.click(screen.getByRole("button", { name: "Exit" }));
    await user.click(screen.getByRole("button", { name: "Leave" }));
    await waitFor(() => {
      expect(html().dataset["roomContrast"]).toBeUndefined();
    });
    expect(html().dataset["fontScale"]).toBe(before);
    expect(localStorage.getItem(VIEW_KEY)).not.toBeNull();
  });

  test("f02_r05_display_menu_ignores_a_bad_stored_value", async () => {
    localStorage.setItem(VIEW_KEY, "{not json");
    const first = await open();
    expect(html().dataset["roomContrast"]).toBeUndefined();
    first.unmount();
    localStorage.setItem(VIEW_KEY, JSON.stringify({ size: 55, contrast: "neon" }));
    await open({ gateway: first.gateway });
    expect(html().dataset["roomContrast"]).toBeUndefined();
    expect(html().dataset["fontScale"]).toBe("100");
  });

  test("f02_r05_display_menu_by_keyboard", async () => {
    const user = userEvent.setup();
    const rig = await open();
    const button = screen.getByRole("button", { name: "Display" });
    for (let i = 0; i < 30 && document.activeElement !== button; i += 1) {
      await user.tab();
    }
    expect(button).toHaveFocus();
    expect(button).toHaveAttribute("aria-expanded", "false");
    await user.keyboard("{Enter}");
    expect(button).toHaveAttribute("aria-expanded", "true");
    await user.tab();
    expect(screen.getByRole("radio", { name: "100%" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("radio", { name: "115%" })).toBeChecked();
    expect(html().dataset["fontScale"]).toBe("115");
    for (const name of ["Black on white", "White on black", "Yellow on black", "Default"]) {
      await user.click(screen.getByRole("radio", { name }));
      expect(await violationsIn(rig.container)).toEqual([]);
    }
    await user.keyboard("{Escape}");
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(button).toHaveFocus();
  });

  test("f02_r05_tools_at_360px_do_not_overflow", async () => {
    setViewport(360);
    await open();
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      document.documentElement.clientWidth,
    );
    const css = readFileSync(resolve(process.cwd(), "src/features/room/room.css"), "utf8");
    const rule = (selector: string) => {
      const start = css.indexOf(`${selector} {`);
      return css.slice(start, css.indexOf("}", start));
    };
    expect(rule(".room-tools")).toContain("flex-wrap: wrap");
    expect(rule(".room-tools .ui-button")).toContain("min-height: var(--tap-target)");
    expect(rule(".room-view__panel")).toContain("calc(100vw");
    expect(rule(".room-view__option")).toContain("min-height: var(--tap-target)");
  });
});
