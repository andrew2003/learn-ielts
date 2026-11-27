import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, test } from "vitest";

import { Tabs } from "./Tabs";
import { violationsIn } from "./test/a11y";

type Name = "page" | "split" | "third";

function Harness() {
  const [value, setValue] = useState<Name>("page");
  return (
    <Tabs<Name>
      label="View"
      value={value}
      onChange={setValue}
      tabs={[
        { value: "page", label: "Original page", panel: <p>the page</p> },
        { value: "split", label: "Split version", panel: <input aria-label="kept" /> },
        { value: "third", label: "Third", panel: <p>three</p> },
      ]}
    />
  );
}

test("f01_r14_tabs_component_keyboard", async () => {
  const user = userEvent.setup();
  const { container } = render(<Harness />);
  expect(screen.getByRole("tablist", { name: "View" })).toBeInTheDocument();
  const [first, second, third] = screen.getAllByRole("tab");
  expect(first).toHaveAttribute("aria-selected", "true");
  expect(second).toHaveAttribute("aria-selected", "false");
  expect(first).toHaveAttribute("tabindex", "0");
  expect(second).toHaveAttribute("tabindex", "-1");

  first?.focus();
  await user.keyboard("{ArrowRight}");
  expect(second).toHaveFocus();
  expect(second).toHaveAttribute("aria-selected", "true");
  await user.keyboard("{End}");
  expect(third).toHaveFocus();
  await user.keyboard("{ArrowRight}");
  expect(first).toHaveFocus();
  await user.keyboard("{ArrowLeft}");
  expect(third).toHaveFocus();
  await user.keyboard("{Home}");
  expect(first).toHaveFocus();
  expect(first).toHaveAttribute("aria-selected", "true");
  expect(await violationsIn(container)).toEqual([]);
});

test("f01_r14_tabs_hidden_panel_stays_mounted", async () => {
  const user = userEvent.setup();
  render(<Harness />);
  await user.click(screen.getByRole("tab", { name: "Split version" }));
  const kept = screen.getByLabelText("kept");
  await user.type(kept, "abc");
  await user.click(screen.getByRole("tab", { name: "Original page" }));
  const hidden = document.querySelector<HTMLInputElement>("input[aria-label='kept']");
  expect(hidden).not.toBeNull();
  expect(hidden?.closest("[role='tabpanel']")).toHaveAttribute("hidden");
  expect(hidden?.value).toBe("abc");
  expect(screen.getByRole("tabpanel")).toHaveTextContent("the page");
  const panels = document.querySelectorAll("[role='tabpanel']");
  expect(panels).toHaveLength(3);
  expect(screen.getByRole("tab", { name: "Original page" })).toHaveAttribute(
    "aria-controls",
    panels[0]?.id,
  );
});
