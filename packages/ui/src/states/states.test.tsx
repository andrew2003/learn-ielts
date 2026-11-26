import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { violationsIn } from "../test/a11y";
import { Button } from "../Button";
import { EmptyState } from "./EmptyState";
import { ErrorState } from "./ErrorState";
import { LoadingState } from "./LoadingState";
import { OfflineBanner } from "./OfflineBanner";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

test("f13_r08_states_loading_waits_300ms_then_skeleton_then_retry_at_10s", async () => {
  const onRetry = vi.fn();
  render(<LoadingState label="Loading" retryLabel="Retry" onRetry={onRetry} />);

  await act(() => vi.advanceTimersByTimeAsync(299));
  expect(screen.queryByTestId("skeleton")).not.toBeInTheDocument();
  await act(() => vi.advanceTimersByTimeAsync(1));
  expect(screen.getByTestId("skeleton")).toBeInTheDocument();
  expect(screen.queryByRole("button")).not.toBeInTheDocument();

  await act(() => vi.advanceTimersByTimeAsync(9_699));
  expect(screen.queryByRole("button")).not.toBeInTheDocument();
  await act(() => vi.advanceTimersByTimeAsync(1));
  expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
});

test("f13_r08_states_empty_has_exactly_one_action", () => {
  render(<EmptyState message="Nothing yet" action={<Button>Go home</Button>} />);
  expect(screen.getByText("Nothing yet")).toBeInTheDocument();
  expect(screen.getAllByRole("button")).toHaveLength(1);
});

test("f13_r08_states_fixable_error_keeps_children", () => {
  render(
    <ErrorState kind="fixable" title="Wrong code" message="Try again">
      <input aria-label="code" defaultValue="123" />
    </ErrorState>,
  );
  expect(screen.getByRole("textbox", { name: "code" })).toHaveValue("123");
  expect(screen.queryByText("trace")).not.toBeInTheDocument();
});

test("f13_r08_states_system_error_shows_and_copies_trace_id", async () => {
  vi.useRealTimers();
  const user = userEvent.setup();
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  const onRetry = vi.fn();
  render(
    <ErrorState
      kind="system"
      title="Sorry"
      traceId="trace-123"
      traceLabel="Code"
      copyLabel="Copy"
      copiedLabel="Copied"
      retryLabel="Retry"
      onRetry={onRetry}
    />,
  );
  expect(screen.getByText("trace-123")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Copy" }));
  expect(writeText).toHaveBeenCalledWith("trace-123");
  expect(await screen.findByRole("button", { name: "Copied" })).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(onRetry).toHaveBeenCalled();
  vi.unstubAllGlobals();
});

test("f13_r08_states_offline_banner_is_a_status", () => {
  render(<OfflineBanner>You are offline</OfflineBanner>);
  expect(screen.getByRole("status")).toHaveTextContent("You are offline");
});

test("t1_71_states_have_no_a11y_violations", async () => {
  vi.useRealTimers();
  const { container } = render(
    <>
      <LoadingState label="Loading" retryLabel="Retry" />
      <EmptyState message="Empty" action={<Button>Do</Button>} />
      <ErrorState kind="system" title="Sorry" traceId="t" traceLabel="Code" copyLabel="Copy" />
    </>,
  );
  expect(await violationsIn(container)).toEqual([]);
});
