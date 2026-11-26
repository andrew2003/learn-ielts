import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";

import { LOGIN_EMAIL_STORAGE_KEY } from "./LoginPage";
import { FakeGateway, RIGHT_CODE } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";

const OTP = "POST /api/v1/auth/otp";
const VERIFY = "POST /api/v1/auth/otp/verify";

afterEach(() => {
  vi.useRealTimers();
});

async function openLogin(path = "/login", gateway = new FakeGateway()) {
  const user = userEvent.setup();
  const view = renderApp({ path, gateway });
  await screen.findByRole("textbox", { name: /Email/ });
  return { user, ...view };
}

async function requestCode(user: ReturnType<typeof userEvent.setup>, email = "me@example.test") {
  await user.type(screen.getByRole("textbox", { name: /Email/ }), email);
  await user.click(screen.getByRole("button", { name: "Send code" }));
  await screen.findByRole("textbox", { name: /6-digit code/ });
}

async function typeCode(user: ReturnType<typeof userEvent.setup>, code: string) {
  const field = screen.getByRole("textbox", { name: /6-digit code/ });
  await user.clear(field);
  await user.type(field, code);
}

function fakeClock() {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
}

test("f10_r03_login_wrong_code_keeps_email_and_focus", async () => {
  const { user } = await openLogin();
  await requestCode(user);
  await typeCode(user, "000000");
  await user.click(screen.getByRole("button", { name: "Sign in" }));

  const field = await screen.findByRole("textbox", { name: /6-digit code/ });
  expect(
    await screen.findByText("That code is not right. Check it and try again."),
  ).toBeInTheDocument();
  expect(field).toHaveFocus();
  expect(field).toHaveValue("000000");
  expect(screen.getByText("me@example.test")).toBeInTheDocument();
  expect(document.body.textContent).not.toContain("OTP_INVALID");
});

test("f10_r03_login_expired_code_offers_new_code", async () => {
  const { user, gateway } = await openLogin();
  gateway.script(VERIFY, { status: 410, code: "OTP_EXPIRED" });
  await requestCode(user);
  await typeCode(user, RIGHT_CODE);
  await user.click(screen.getByRole("button", { name: "Sign in" }));

  expect(await screen.findByText(/This code has expired/)).toBeInTheDocument();
  expect(screen.queryByRole("textbox", { name: /6-digit code/ })).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Send a new code" }));
  await screen.findByRole("textbox", { name: /6-digit code/ });

  expect(gateway.count(OTP)).toBe(2);
  const keys = gateway.calls.filter((c) => c.method === "POST").map((c) => c.key);
  expect(new Set(keys).size).toBe(keys.length);
  expect(screen.getByText("me@example.test")).toBeInTheDocument();
});

test("f10_r03_login_locked_after_five_offers_only_a_new_code", async () => {
  const { user, gateway } = await openLogin();
  gateway.script(VERIFY, { status: 429, code: "OTP_LOCKED" });
  await requestCode(user);
  await typeCode(user, "111111");
  await user.click(screen.getByRole("button", { name: "Sign in" }));

  expect(await screen.findByText(/Too many wrong codes/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Sign in" })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Send a new code" })).toBeEnabled();
});

test("f10_r03_login_rate_limited_counts_down_from_retry_after", async () => {
  const { user, gateway } = await openLogin();
  gateway.script(OTP, { status: 429, code: "OTP_RATE_LIMITED", retryAfter: 30 });
  await user.type(screen.getByRole("textbox", { name: /Email/ }), "me@example.test");
  fakeClock();
  await user.click(screen.getByRole("button", { name: "Send code" }));

  expect(await screen.findByText(/You can try again in 30 s/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Send code" })).toBeDisabled();
  act(() => {
    vi.advanceTimersByTime(29_000);
  });
  expect(screen.getByRole("button", { name: "Send code" })).toBeDisabled();
  act(() => {
    vi.advanceTimersByTime(1_000);
  });
  expect(screen.getByRole("button", { name: "Send code" })).toBeEnabled();
});

test("f10_r03_login_resend_waits_resend_after", async () => {
  const { user } = await openLogin();
  await user.type(screen.getByRole("textbox", { name: /Email/ }), "me@example.test");
  fakeClock();
  await user.click(screen.getByRole("button", { name: "Send code" }));
  await screen.findByRole("textbox", { name: /6-digit code/ });

  const announcement = screen.getByTestId("resend-announcement");
  expect(announcement).toHaveTextContent("You can ask for a new code in 60 seconds.");
  expect(screen.getByRole("button", { name: "Send again in 60 s" })).toBeDisabled();

  const seen = new Set<string>();
  for (let second = 0; second < 59; second += 1) {
    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    seen.add(announcement.textContent);
  }
  expect([...seen]).toEqual(["You can ask for a new code in 60 seconds."]);
  expect(screen.getByRole("button", { name: "Send again in 1 s" })).toBeDisabled();

  act(() => {
    vi.advanceTimersByTime(1_000);
  });
  expect(screen.getByRole("button", { name: "Send again" })).toBeEnabled();
  expect(announcement).toHaveTextContent("You can ask for a new code now.");
});

test("f10_r03_login_double_click_and_retry_reuse_the_key", async () => {
  const { user, gateway } = await openLogin();
  await user.type(screen.getByRole("textbox", { name: /Email/ }), "me@example.test");
  await user.dblClick(screen.getByRole("button", { name: "Send code" }));
  await screen.findByRole("textbox", { name: /6-digit code/ });
  expect(gateway.count(OTP)).toBe(1);

  gateway.script(VERIFY, "network");
  await typeCode(user, RIGHT_CODE);
  await user.click(screen.getByRole("button", { name: "Sign in" }));
  expect(await screen.findByText("No connection")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByRole("heading", { level: 1, name: "Home" });

  const verifies = gateway.calls.filter((c) => c.path.endsWith("/otp/verify"));
  expect(verifies).toHaveLength(2);
  expect(verifies[0]?.key).toBe(verifies[1]?.key);
});

test("f10_r03_login_send_key_is_kept_for_the_same_email_and_new_for_another", async () => {
  const { user, gateway } = await openLogin();
  const emailField = screen.getByRole("textbox", { name: /Email/ });
  gateway.script(OTP, "network", "network", "network");
  await user.type(emailField, "me@example.test");
  await user.click(screen.getByRole("button", { name: "Send code" }));
  await screen.findByText("No connection");
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(gateway.count(OTP)).toBe(2);
  });
  await screen.findByText("No connection");

  await user.clear(emailField);
  await user.type(emailField, "other@example.test");
  await user.click(screen.getByRole("button", { name: "Send code" }));
  await waitFor(() => {
    expect(gateway.count(OTP)).toBe(3);
  });

  const sends = gateway.calls.filter((c) => c.path === "/api/v1/auth/otp");
  expect(sends[0]?.key).toBe(sends[1]?.key);
  expect(sends[2]?.key).not.toBe(sends[1]?.key);
});

test("f10_r03_login_verify_key_is_kept_for_the_same_code_and_new_for_another", async () => {
  const { user, gateway } = await openLogin();
  await requestCode(user);
  gateway.script(VERIFY, "network", "network", "network");

  await typeCode(user, "111111");
  await user.click(screen.getByRole("button", { name: "Sign in" }));
  await screen.findByText("No connection");
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(gateway.count(VERIFY)).toBe(2);
  });
  await screen.findByText("No connection");

  await typeCode(user, "222222");
  await user.click(screen.getByRole("button", { name: "Sign in" }));
  await waitFor(() => {
    expect(gateway.count(VERIFY)).toBe(3);
  });

  const verifies = gateway.calls.filter((c) => c.path === "/api/v1/auth/otp/verify");
  expect(verifies[0]?.key).toBe(verifies[1]?.key);
  expect(verifies[2]?.key).not.toBe(verifies[1]?.key);
});

test("f10_r03_login_email_survives_reload_and_code_is_never_stored", async () => {
  const { user, unmount } = await openLogin();
  await requestCode(user);
  await typeCode(user, "654321");
  expect(sessionStorage.getItem(LOGIN_EMAIL_STORAGE_KEY)).toBe("me@example.test");
  unmount();

  renderApp({ path: "/login", gateway: new FakeGateway() });
  const field = await screen.findByRole("textbox", { name: /Email/ });
  expect(field).toHaveValue("me@example.test");

  const stored =
    JSON.stringify(Object.entries(sessionStorage)) +
    JSON.stringify(Object.entries(localStorage)) +
    window.location.href;
  expect(stored).not.toContain("654321");
});

test("f10_r03_login_paste_and_shape_of_code", async () => {
  const { user, gateway } = await openLogin();
  await requestCode(user);
  const field = screen.getByRole("textbox", { name: /6-digit code/ });

  await user.click(field);
  await user.paste("123 456");
  expect(field).toHaveValue("123456");

  await user.clear(field);
  await user.type(field, "12ab3");
  expect(field).toHaveValue("123");
  await user.type(field, "45");
  expect(field).toHaveValue("12345");
  expect(screen.getByRole("button", { name: "Sign in" })).toBeDisabled();
  expect(gateway.count(VERIFY)).toBe(0);
});

test.each(["//evil.test", "/\\evil", "https://evil.test", "javascript:alert(1)", "/a//b"])(
  "f10_r03_login_success_rejects_open_redirect_%s",
  async (next) => {
    const { user } = await openLogin(`/login?next=${encodeURIComponent(next)}`);
    await requestCode(user);
    await typeCode(user, RIGHT_CODE);
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Home" })).toBeInTheDocument();
  },
);

test("f10_r03_login_success_goes_to_next", async () => {
  const { user, router } = await openLogin("/login?next=%2Faccount");
  await requestCode(user);
  await typeCode(user, RIGHT_CODE);
  await user.click(screen.getByRole("button", { name: "Sign in" }));
  expect(await screen.findByRole("heading", { level: 1, name: "Account" })).toBeInTheDocument();
  expect(router.state.location.pathname).toBe("/account");
});

test("f10_r03_login_offline_and_server_error_states", async () => {
  const { user, gateway } = await openLogin();
  gateway.script(OTP, "network");
  await user.type(screen.getByRole("textbox", { name: /Email/ }), "me@example.test");
  await user.click(screen.getByRole("button", { name: "Send code" }));
  expect(await screen.findByText("No connection")).toBeInTheDocument();
  expect(screen.getByRole("textbox", { name: /Email/ })).toHaveValue("me@example.test");

  gateway.script(OTP, { status: 500, code: "INTERNAL", traceId: "trace-500" });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("trace-500")).toBeInTheDocument();
  expect(screen.getByRole("textbox", { name: /Email/ })).toHaveValue("me@example.test");

  await user.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByRole("textbox", { name: /6-digit code/ });
});

test("f10_r03_login_bad_email_shape_is_a_fixable_message_without_a_request", async () => {
  const { user, gateway } = await openLogin();
  await user.type(screen.getByRole("textbox", { name: /Email/ }), "not-an-email");
  await user.click(screen.getByRole("button", { name: "Send code" }));
  expect(await screen.findByText(/Enter an email address like/)).toBeInTheDocument();
  expect(gateway.count(OTP)).toBe(0);
});

test("f10_r03_login_change_email_goes_back_with_the_email_kept", async () => {
  const { user } = await openLogin();
  await requestCode(user);
  await user.click(screen.getByRole("button", { name: "Change email" }));
  expect(await screen.findByRole("textbox", { name: /Email/ })).toHaveValue("me@example.test");
  await waitFor(() => {
    expect(screen.getByRole("textbox", { name: /Email/ })).toHaveFocus();
  });
});

test("f10_r03_signed_in_user_is_redirected_from_login_and_guarded_pages", async () => {
  const signedIn = renderApp({ path: "/login" });
  expect(await screen.findByRole("heading", { level: 1, name: "Home" })).toBeInTheDocument();
  expect(signedIn.router.state.location.pathname).toBe("/");
  signedIn.unmount();

  const signedOut = renderApp({ path: "/account", gateway: new FakeGateway() });
  await screen.findByRole("textbox", { name: /Email/ });
  expect(signedOut.router.state.location.pathname).toBe("/login");
  expect(signedOut.router.state.location.search).toBe("?next=%2Faccount");
});
