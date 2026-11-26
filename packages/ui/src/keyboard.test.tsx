import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, test, vi } from "vitest";

import { Button } from "./Button";
import { ConfirmDialog, Dialog } from "./Dialog";
import { Notice } from "./Notice";
import { Table } from "./Table";
import { TextField } from "./TextField";
import { ToastRegion } from "./ToastRegion";

function DialogHarness({ onConfirm }: { onConfirm: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        onClick={() => {
          setOpen(true);
        }}
      >
        opener
      </Button>
      <ConfirmDialog
        open={open}
        onOpenChange={setOpen}
        title="Sure?"
        description="Explain"
        closeLabel="close"
        confirmLabel="yes"
        cancelLabel="no"
        onConfirm={onConfirm}
      />
    </>
  );
}

test("t1_71_button_textfield_table_dialog_notice_keyboard", async () => {
  const user = userEvent.setup();
  const onClick = vi.fn();
  render(
    <>
      <Button onClick={onClick}>go</Button>
      <TextField label="Email" hint="We never share it" error="Bad email" />
      <Table
        caption="cap"
        regionLabel="scroll"
        columns={[
          { key: "a", header: "A" },
          { key: "b", header: "B" },
        ]}
        rows={[{ id: "1", cells: { a: "x", b: "y" } }]}
      />
      <Notice kind="warning">Careful</Notice>
    </>,
  );

  await user.tab();
  expect(screen.getByRole("button", { name: "go" })).toHaveFocus();
  await user.keyboard("{Enter}");
  await user.keyboard(" ");
  expect(onClick).toHaveBeenCalledTimes(2);

  await user.click(screen.getByText("Email"));
  const input = screen.getByRole("textbox", { name: "Email" });
  expect(input).toHaveFocus();
  expect(input).toHaveAccessibleDescription("We never share it Bad email");
  expect(input).toHaveAttribute("aria-invalid", "true");

  await user.tab();
  expect(screen.getByRole("region", { name: "scroll" })).toHaveFocus();
  expect(screen.getAllByRole("columnheader")).toHaveLength(2);
  expect(screen.getByRole("rowheader", { name: "x" })).toBeInTheDocument();
  expect(screen.getByText("Careful")).toBeInTheDocument();
});

test("t1_71_dialog_traps_focus_closes_with_escape_and_returns_focus", async () => {
  const user = userEvent.setup();
  const onConfirm = vi.fn();
  render(<DialogHarness onConfirm={onConfirm} />);
  const opener = screen.getByRole("button", { name: "opener" });

  await user.tab();
  expect(opener).toHaveFocus();
  await user.keyboard("{Enter}");
  const dialog = screen.getByRole("dialog", { name: "Sure?" });
  expect(dialog).toHaveAccessibleDescription("Explain");

  for (let i = 0; i < 6; i += 1) {
    await user.tab();
    expect(dialog).toContainElement(document.activeElement as HTMLElement);
  }

  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  await waitFor(() => {
    expect(opener).toHaveFocus();
  });

  await user.click(opener);
  await user.click(screen.getByRole("button", { name: "yes" }));
  expect(onConfirm).toHaveBeenCalledTimes(1);
  await user.click(screen.getByRole("button", { name: "no" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

test("t1_71_plain_dialog_has_a_close_button", async () => {
  const user = userEvent.setup();
  const onOpenChange = vi.fn();
  render(
    <Dialog open onOpenChange={onOpenChange} title="T" description="D" closeLabel="shut">
      body
    </Dialog>,
  );
  await user.click(screen.getByRole("button", { name: "shut" }));
  expect(onOpenChange).toHaveBeenCalledWith(false);
});

test("t1_71_toast_closes_with_escape_and_pauses_on_focus", async () => {
  vi.useFakeTimers();
  try {
    const onDismiss = vi.fn();
    render(
      <ToastRegion
        toasts={[{ id: "a", content: "Saved" }]}
        onDismiss={onDismiss}
        closeLabel="close"
      />,
    );
    expect(screen.getByRole("status")).toHaveTextContent("Saved");

    const close = screen.getByRole("button", { name: "close" });
    close.focus();
    await vi.advanceTimersByTimeAsync(20_000);
    expect(onDismiss).not.toHaveBeenCalled();

    close.blur();
    await vi.advanceTimersByTimeAsync(7_999);
    expect(onDismiss).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(2);
    expect(onDismiss).toHaveBeenCalledWith("a");
  } finally {
    vi.useRealTimers();
  }
});

test("t1_71_toast_escape_dismisses", async () => {
  const user = userEvent.setup();
  const onDismiss = vi.fn();
  render(
    <ToastRegion
      toasts={[{ id: "a", content: "Saved" }]}
      onDismiss={onDismiss}
      closeLabel="close"
    />,
  );
  await user.tab();
  await user.keyboard("{Escape}");
  expect(onDismiss).toHaveBeenCalledWith("a");
});
