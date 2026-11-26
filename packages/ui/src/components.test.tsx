import { createRef } from "react";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";

import { Badge } from "./Badge";
import { Button } from "./Button";
import { ICON_NAMES, Icon } from "./Icon";
import { Notice } from "./Notice";
import { TextField } from "./TextField";
import { violationsIn } from "./test/a11y";

test("t1_71_button_loading_blocks_clicks_and_sets_busy", async () => {
  const user = userEvent.setup();
  const onClick = vi.fn();
  render(
    <Button loading onClick={onClick}>
      save
    </Button>,
  );
  const button = screen.getByRole("button", { name: "save" });
  expect(button).toHaveAttribute("aria-busy", "true");
  await user.click(button);
  expect(onClick).not.toHaveBeenCalled();
});

test("t1_71_button_and_textfield_forward_refs", () => {
  const buttonRef = createRef<HTMLButtonElement>();
  const inputRef = createRef<HTMLInputElement>();
  render(
    <>
      <Button ref={buttonRef}>a</Button>
      <TextField
        ref={inputRef}
        label="b"
        inputMode="numeric"
        maxLength={6}
        autoComplete="one-time-code"
        required
      />
    </>,
  );
  expect(buttonRef.current).toBeInstanceOf(HTMLButtonElement);
  expect(inputRef.current).toBeInstanceOf(HTMLInputElement);
  expect(inputRef.current).toHaveAttribute("maxlength", "6");
  expect(inputRef.current).toBeRequired();
});

test("t1_71_notice_always_has_icon_and_text", () => {
  for (const kind of ["info", "success", "warning", "error"] as const) {
    const { container, unmount } = render(<Notice kind={kind}>text {kind}</Notice>);
    expect(container.querySelector("svg")).not.toBeNull();
    expect(screen.getByText(`text ${kind}`)).toBeInTheDocument();
    unmount();
  }
});

test("t1_71_icons_are_decorative", () => {
  const { container } = render(
    <>
      {ICON_NAMES.map((name) => (
        <Icon key={name} name={name} />
      ))}
    </>,
  );
  const svgs = container.querySelectorAll("svg");
  expect(svgs).toHaveLength(ICON_NAMES.length);
  svgs.forEach((svg) => {
    expect(svg).toHaveAttribute("aria-hidden", "true");
  });
});

test("t1_71_basic_components_have_no_a11y_violations", async () => {
  const { container } = render(
    <>
      <Button disabled>d</Button>
      <Button variant="danger-text" loading>
        l
      </Button>
      <TextField label="Field" hint="hint" error="bad" />
      <Badge tone="ai">AI</Badge>
      <Notice kind="error">oops</Notice>
    </>,
  );
  expect(await violationsIn(container)).toEqual([]);
});
