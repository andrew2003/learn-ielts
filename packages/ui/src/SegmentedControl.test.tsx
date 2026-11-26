import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, test, vi } from "vitest";

import { SegmentedControl } from "./SegmentedControl";
import { violationsIn } from "./test/a11y";

type Mode = "a" | "b" | "c";

function Harness({ onChange }: { onChange: (value: Mode) => void }) {
  const [value, setValue] = useState<Mode>("a");
  return (
    <>
      <button type="button">before</button>
      <SegmentedControl<Mode>
        label="Mode"
        value={value}
        onChange={(next) => {
          setValue(next);
          onChange(next);
        }}
        options={[
          { value: "a", label: "Alpha" },
          { value: "b", label: "Beta", icon: "sun", hideLabel: true },
          { value: "c", label: "Gamma", icon: "moon", hideLabel: true },
        ]}
      />
    </>
  );
}

test("f10_r13_segmented_control_keyboard_and_names", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  const { container } = render(<Harness onChange={onChange} />);

  const group = screen.getByRole("group", { name: "Mode" });
  expect(group.tagName).toBe("FIELDSET");
  expect(screen.getAllByRole("radio")).toHaveLength(3);
  for (const name of ["Alpha", "Beta", "Gamma"]) {
    expect(screen.getByRole("radio", { name })).toBeInTheDocument();
  }

  await user.tab();
  expect(screen.getByRole("button", { name: "before" })).toHaveFocus();
  await user.tab();
  expect(screen.getByRole("radio", { name: "Alpha" })).toHaveFocus();
  await user.keyboard("{ArrowRight}");
  expect(screen.getByRole("radio", { name: "Beta" })).toBeChecked();
  expect(onChange).toHaveBeenCalledTimes(1);
  expect(onChange).toHaveBeenLastCalledWith("b");

  await user.click(screen.getByRole("radio", { name: "Gamma" }));
  expect(onChange).toHaveBeenCalledTimes(2);
  expect(await violationsIn(container)).toEqual([]);
});
