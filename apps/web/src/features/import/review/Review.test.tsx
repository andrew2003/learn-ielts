import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { FakeGateway } from "../../../test/fake-gateway";
import { renderApp } from "../../../test/render-app";
import { makeQuestion, seedPreview } from "../../../test/section-fixtures";
import { setViewport } from "../../../test/viewport";

beforeEach(() => {
  setViewport(1280);
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const REGION = { page: 5, bbox: [0.12, 0.41, 0.8, 0.45] };

function seed(gateway = new FakeGateway({ signedIn: true })) {
  const id = seedPreview(gateway, {
    questions: [
      makeQuestion(1, {
        prompt: "First prompt",
        page_ref: { page: 2, bbox: [0.1, 0.1, 0.5, 0.2] },
      }),
      makeQuestion(5, { prompt: "No region here" }),
      makeQuestion(12, { prompt: "Twelve prompt", page_ref: REGION }),
    ],
  });
  return { gateway, id };
}

function openPreview(gateway: FakeGateway, id: string, language: "en" | "vi" = "en") {
  return renderApp({ path: `/import/${id}/preview`, gateway, language });
}

test("f01_r14_click_question_goes_to_its_region", async () => {
  const { gateway, id } = seed();
  openPreview(gateway, id);
  const user = userEvent.setup();
  expect(await screen.findByText("Twelve prompt")).toBeInTheDocument();
  expect(await screen.findByAltText("Scanned page 2 of the file")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: /Twelve prompt/ }));
  expect(await screen.findByAltText("Scanned page 5 of the file")).toBeInTheDocument();
  const region = screen.getByTestId("page-region");
  expect(region.style.left).toBe("12%");
  expect(region.style.top).toBe("41%");
  expect(region.style.width).toBe("68%");
  expect(region.style.height).toBe("4%");
  expect(region).toHaveAttribute("aria-hidden", "true");
  expect(screen.getByText("Region of question 12")).toBeInTheDocument();
  const sheet = region.parentElement;
  expect(Number.parseInt(sheet?.style.width ?? "0", 10)).toBeGreaterThan(100);
  expect(screen.getByRole("button", { name: /Twelve prompt/ })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
});

test("f01_r14_question_without_region_keeps_page", async () => {
  const { gateway, id } = seed();
  openPreview(gateway, id);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: /Twelve prompt/ }));
  await screen.findByAltText("Scanned page 5 of the file");
  await user.click(screen.getByRole("button", { name: /No region here/ }));
  expect(screen.getByText("No page region for this question.")).toBeInTheDocument();
  expect(screen.getByAltText("Scanned page 5 of the file")).toBeInTheDocument();
  expect(screen.queryByTestId("page-region")).not.toBeInTheDocument();
});

test("f01_r14_phone_has_two_tabs", async () => {
  setViewport(360);
  const { gateway, id } = seed();
  openPreview(gateway, id);
  const user = userEvent.setup();
  const tabs = await screen.findAllByRole("tab");
  expect(tabs.map((tab) => tab.textContent)).toEqual(["Original page", "Split version"]);
  const split = screen.getByRole("tabpanel", { name: "Split version" });
  expect(within(split).getByText("Twelve prompt")).toBeInTheDocument();
  const card = screen
    .getAllByRole("listitem")
    .find((item) => item.getAttribute("data-question") === "12");
  expect(card).toBeDefined();
  await user.click(within(card as HTMLElement).getByRole("button", { name: "Show on page" }));
  expect(screen.getByRole("tab", { name: "Original page" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(await screen.findByAltText("Scanned page 5 of the file")).toBeInTheDocument();
  expect(screen.getByTestId("page-region")).toBeInTheDocument();
  await user.click(screen.getByRole("tab", { name: "Split version" }));
  expect(card).toHaveAttribute("aria-current", "true");
  expect(document.querySelector("[data-testid='page-region']")).not.toBeNull();
});

/** Give elements a layout: nothing inside a hidden panel has a size, as in a browser. */
function fakeLayout() {
  const names = ["offsetWidth", "offsetHeight", "clientWidth", "clientHeight"] as const;
  const sizes = { offsetWidth: 1000, offsetHeight: 1400, clientWidth: 400, clientHeight: 600 };
  const saved = names.map(
    (name) => [name, Object.getOwnPropertyDescriptor(HTMLElement.prototype, name)] as const,
  );
  for (const name of names) {
    Object.defineProperty(HTMLElement.prototype, name, {
      configurable: true,
      get(this: HTMLElement) {
        return this.closest("[hidden]") === null ? sizes[name] : 0;
      },
    });
  }
  const scrollTo = vi.fn();
  HTMLElement.prototype.scrollTo = scrollTo;
  const restore = () => {
    for (const [name, descriptor] of saved) {
      if (descriptor !== undefined) {
        Object.defineProperty(HTMLElement.prototype, name, descriptor);
      }
    }
    Reflect.deleteProperty(HTMLElement.prototype, "scrollTo");
  };
  return { scrollTo, restore };
}

test("f01_r14_show_on_page_centres_the_region_once_the_tab_is_visible", async () => {
  setViewport(360);
  const layout = fakeLayout();
  try {
    const { gateway, id } = seed();
    openPreview(gateway, id);
    const user = userEvent.setup();
    fireEvent.load(await screen.findByAltText("Scanned page 2 of the file"));
    await user.click(screen.getByRole("button", { name: /Twelve prompt/ }));
    fireEvent.load(await screen.findByAltText("Scanned page 5 of the file"));
    expect(layout.scrollTo).not.toHaveBeenCalled();
    const card = screen
      .getAllByRole("listitem")
      .find((item) => item.getAttribute("data-question") === "12");
    await user.click(within(card as HTMLElement).getByRole("button", { name: "Show on page" }));
    await waitFor(() => {
      expect(layout.scrollTo).toHaveBeenCalled();
    });
    const [options] = layout.scrollTo.mock.lastCall as [{ left: number; top: number }];
    expect(options.left).toBeCloseTo(0.46 * 1000 - 200);
    expect(options.top).toBeCloseTo(0.43 * 1400 - 300);
  } finally {
    layout.restore();
  }
});

test("f01_r14_wide_view_has_both_panes_and_no_tabs", async () => {
  const { gateway, id } = seed();
  openPreview(gateway, id);
  expect(await screen.findByText("Twelve prompt")).toBeInTheDocument();
  expect(screen.queryByRole("tab")).not.toBeInTheDocument();
  expect(screen.getByRole("region", { name: "Original page" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Show on page" })).not.toBeInTheDocument();
});

test("f01_r14_zoom_buttons_keys_and_limits", async () => {
  const { gateway, id } = seed();
  openPreview(gateway, id);
  const user = userEvent.setup();
  await screen.findByText("Twelve prompt");
  const scroll = screen.getByRole("region", { name: /Page image/ });
  scroll.focus();
  expect(screen.getByText("100%")).toBeInTheDocument();
  for (let i = 0; i < 10; i += 1) {
    await user.keyboard("+");
  }
  expect(screen.getByText("400%")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Zoom in" })).toBeDisabled();
  await user.keyboard("-");
  expect(screen.getByText("350%")).toBeInTheDocument();
  await user.keyboard("0");
  expect(screen.getByText("100%")).toBeInTheDocument();
  for (let i = 0; i < 10; i += 1) {
    await user.click(
      screen.getByRole("button", { name: "Zoom out" }).hasAttribute("disabled")
        ? screen.getByRole("button", { name: "Fit width" })
        : screen.getByRole("button", { name: "Zoom out" }),
    );
  }
  expect(screen.getByText("100%")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Zoom out" }));
  expect(screen.getByText("50%")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Zoom out" })).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Fit width" }));
  expect(screen.getByText("100%")).toBeInTheDocument();
  for (const name of ["Previous page", "Next page", "Zoom out", "Zoom in", "Fit width"]) {
    expect(screen.getByRole("button", { name })).toBeInTheDocument();
  }
});

test("f01_r14_page_link_expires_and_is_renewed", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const { gateway, id } = seed();
  gateway.content.sections.pageLifetimeMs = 30_000;
  openPreview(gateway, id);
  await screen.findByAltText("Scanned page 2 of the file");
  const first = gateway.content.sections.pageCalls;
  expect(first).toBe(1);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(20_000);
  });
  await waitFor(() => {
    expect(gateway.content.sections.pageCalls).toBeGreaterThan(first);
  });
});

test("f01_r14_image_error_asks_once_then_offers_retry", async () => {
  const { gateway, id } = seed();
  openPreview(gateway, id);
  const user = userEvent.setup();
  const image = await screen.findByAltText("Scanned page 2 of the file");
  const firstUrl = image.getAttribute("src");
  expect(gateway.content.sections.pageCalls).toBe(1);
  act(() => {
    image.dispatchEvent(new Event("error"));
  });
  await waitFor(() => {
    expect(gateway.content.sections.pageCalls).toBe(2);
  });
  const renewed = await waitFor(() => {
    const found = screen.getByAltText("Scanned page 2 of the file");
    expect(found.getAttribute("src")).not.toBe(firstUrl);
    return found;
  });
  act(() => {
    renewed.dispatchEvent(new Event("error"));
  });
  expect(await screen.findByText("The page could not be loaded.")).toBeInTheDocument();
  expect(gateway.content.sections.pageCalls).toBe(2);
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(gateway.content.sections.pageCalls).toBe(3);
  });
  expect(await screen.findByAltText("Scanned page 2 of the file")).toBeInTheDocument();
});

test("f01_r14_rotation_is_not_applied", async () => {
  const { gateway, id } = seed();
  gateway.content.sections.pages.set(`${id}:2`, { rotation: 90, printed: "9" });
  openPreview(gateway, id);
  const image = await screen.findByAltText("Scanned page 2 of the file");
  expect(screen.getByText("Page 2 · printed 9")).toBeInTheDocument();
  expect(image.style.transform).toBe("");
  expect(image.parentElement?.style.transform ?? "").toBe("");
  expect(image.getAttribute("class") ?? "").not.toMatch(/rotate/);
});

test("f01_r14_section_states", async () => {
  const user = userEvent.setup();
  {
    const { gateway, id } = seed();
    gateway.content.sections.setNotReady(id, true);
    const view = openPreview(gateway, id);
    expect(await screen.findByText(/The preview is not ready yet/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back to the import progress" })).toHaveAttribute(
      "href",
      `/import/${id}`,
    );
    view.unmount();
  }
  {
    const { gateway } = seed();
    const view = openPreview(gateway, "0192f3c0-0000-7000-8000-00000000dead");
    expect(
      await screen.findByRole("heading", { name: /not found|could not find/i }),
    ).toBeInTheDocument();
    view.unmount();
  }
  {
    const { gateway, id } = seed();
    gateway.content.sections.sectionScripts.push({ status: 500, code: "INTERNAL" });
    const view = openPreview(gateway, id);
    expect(await screen.findByText(/something went wrong on our side/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Twelve prompt")).toBeInTheDocument();
    view.unmount();
  }
  {
    const gateway = new FakeGateway({ signedIn: true });
    const id = seedPreview(gateway, { questions: [] });
    const view = openPreview(gateway, id);
    expect(await screen.findByText("Nothing was read from this file.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back to the import progress" })).toBeInTheDocument();
    view.unmount();
  }
  {
    const { gateway, id } = seed();
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    const view = openPreview(gateway, id);
    expect(await screen.findByText(/You are offline/)).toBeInTheDocument();
    view.unmount();
  }
  {
    const { gateway, id } = seed();
    gateway.delayNext(`GET /api/v1/imports/${id}/sections/listening`, 450);
    const view = openPreview(gateway, id);
    expect(await screen.findByText("Loading the preview")).toBeInTheDocument();
    expect(await screen.findByText("Twelve prompt")).toBeInTheDocument();
    view.unmount();
  }
});

test("f01_r14_other_users_import_is_not_found", async () => {
  const { gateway, id } = seed();
  gateway.me = { ...gateway.me, id: "0192f3c0-0000-7000-8000-0000000000bb" };
  openPreview(gateway, id);
  expect(
    await screen.findByRole("heading", { name: /not found|could not find/i }),
  ).toBeInTheDocument();
});

test("f01_r04_other_skill_kept_as_original_has_a_line_and_no_screen", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  const created = gateway.content.addImport(gateway.me.id, {
    kind: "test",
    state: "preview",
    sections: {
      listening: { state: "ready", questions: 40 },
      reading: { state: "stored_original" },
    },
  });
  renderApp({ path: `/import/${created.id}`, gateway, language: "en" });
  const open = await screen.findByRole("link", { name: "Open preview" });
  expect(open).toHaveAttribute("href", `/import/${created.id}/preview`);
  expect(screen.getByText(/Reading is kept as the original file/)).toBeInTheDocument();
});
