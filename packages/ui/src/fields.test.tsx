import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";

import { CheckboxField } from "./CheckboxField";
import { ProgressBar } from "./ProgressBar";
import { SelectField } from "./SelectField";
import { violationsIn } from "./test/a11y";

test("t1_43_ui_components_progress_select_checkbox_progress_values", async () => {
  const { container, rerender } = render(<ProgressBar label="Uploading" value={40} max={100} />);
  const bar = screen.getByRole("progressbar", { name: "Uploading" });
  expect(bar).toHaveAttribute("aria-valuenow", "40");
  expect(bar).toHaveAttribute("aria-valuemin", "0");
  expect(bar).toHaveAttribute("aria-valuemax", "100");
  rerender(<ProgressBar label="Uploading" />);
  const indeterminate = screen.getByRole("progressbar", { name: "Uploading" });
  expect(indeterminate).not.toHaveAttribute("aria-valuenow");
  expect(indeterminate).toHaveAttribute("data-indeterminate", "true");
  rerender(<ProgressBar label="Uploading" value={500} max={100} />);
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "100");
  expect(await violationsIn(container)).toEqual([]);
});

test("t1_43_ui_components_progress_select_checkbox_select_by_keyboard", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  const { container } = render(
    <SelectField
      label="Part"
      hint="Pick one"
      error="Two files share this part"
      value="1"
      onChange={(event) => {
        onChange(event.target.value);
      }}
    >
      <option value="1">Part 1</option>
      <option value="2">Part 2</option>
    </SelectField>,
  );
  const select = screen.getByLabelText("Part");
  expect(select).toHaveAttribute("aria-invalid", "true");
  const described = select.getAttribute("aria-describedby") ?? "";
  expect(described).toContain("-hint");
  expect(described).toContain("-error");
  expect(document.getElementById(described.split(" ")[1] ?? "")).toHaveTextContent(
    "Two files share this part",
  );
  await user.tab();
  expect(select).toHaveFocus();
  await user.selectOptions(select, "2");
  expect(onChange).toHaveBeenCalledWith("2");
  expect(await violationsIn(container)).toEqual([]);
});

test("t1_43_ui_components_progress_select_checkbox_checkbox_by_keyboard", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  const { container } = render(
    <CheckboxField
      label="Test 1"
      hint="Page 12"
      checked={false}
      onChange={(event) => {
        onChange(event.target.checked);
      }}
    />,
  );
  const box = screen.getByRole("checkbox", { name: "Test 1" });
  expect(box.getAttribute("aria-describedby")).toContain("-hint");
  await user.tab();
  expect(box).toHaveFocus();
  await user.keyboard(" ");
  expect(onChange).toHaveBeenCalledWith(true);
  expect(await violationsIn(container)).toEqual([]);
});
