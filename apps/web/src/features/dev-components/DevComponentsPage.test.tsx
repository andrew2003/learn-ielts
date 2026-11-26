import { viText } from "../../test/vi";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { renderApp } from "../../test/render-app";

test("t1_71_preview_page_controls", async () => {
  const user = userEvent.setup();
  renderApp({ path: "/dev/components", language: "en" });
  await screen.findByRole("heading", { level: 1, name: "Components" });
  expect(screen.getByRole("main")).toHaveAttribute("data-horizontal-overflow");
  expect(screen.getByRole("main")).toHaveAttribute("data-bar-overlap", "false");

  await user.selectOptions(screen.getByLabelText("Language"), "vi");
  await user.selectOptions(screen.getByLabelText(viText("scale", "dev-components")), "130");
  await user.selectOptions(screen.getByLabelText(viText("theme", "dev-components")), "dark");
  expect(document.documentElement.dataset["fontScale"]).toBe("130");
  expect(document.documentElement.dataset["theme"]).toBe("dark");
  expect(
    screen.getByRole("heading", { level: 2, name: viText("buttons", "dev-components") }),
  ).toBeInTheDocument();
});

test("t1_71_preview_page_reads_the_query_string", async () => {
  renderApp({ path: "/dev/components?lang=vi&scale=130&theme=dark", language: "en" });
  await screen.findByRole("heading", { level: 1, name: viText("title", "dev-components") });
  await waitFor(() => {
    expect(document.documentElement.dataset["fontScale"]).toBe("130");
  });
  expect(document.documentElement.dataset["theme"]).toBe("dark");
  expect(document.documentElement.lang).toBe("vi");
});

test("t1_71_preview_page_is_public_and_shows_every_component", async () => {
  const user = userEvent.setup();
  const { gateway } = renderApp({ path: "/dev/components", language: "en" });
  await screen.findByRole("heading", { level: 1, name: "Components" });
  expect(gateway.calls).toHaveLength(0);

  const main = screen.getByRole("main");
  expect(
    within(main).getByRole("region", { name: "Sample results, scroll sideways" }),
  ).toHaveAttribute("tabindex", "0");
  await user.click(within(main).getByRole("button", { name: "Open dialog" }));
  expect(screen.getByRole("dialog", { name: "Leave this page?" })).toBeInTheDocument();
  await user.keyboard("{Escape}");
  await user.click(within(main).getByRole("button", { name: "Show a message" }));
  expect(await screen.findByText("Saved on this device.")).toBeInTheDocument();
});

test("t1_71_components_have_no_a11y_violations_in_every_state", async () => {
  for (const language of ["en", "vi"] as const) {
    const view = renderApp({ path: "/dev/components", language, theme: "dark", fontScale: 130 });
    await screen.findByRole("region", {
      name: new RegExp(`Sample results|${viText("tableCaption", "dev-components")}`),
    });
    expect(await violationsIn(view.container)).toEqual([]);
    view.unmount();
  }
});
