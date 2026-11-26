import { viText } from "../../test/vi";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";

import { FakeGateway, makeDevice } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";

const LIST = "GET /api/v1/me/devices";

function gatewayWith(
  devices = [makeDevice(1, { current: true }), makeDevice(2), makeDevice(3)],
  pageSize = 20,
) {
  return new FakeGateway({ signedIn: true, devices, pageSize });
}

test("f10_r10_logout_clears_everything", async () => {
  const user = userEvent.setup();
  const { gateway, router, queryClient } = renderApp({ path: "/account" });
  await screen.findByRole("heading", { level: 1, name: "Account" });
  expect(screen.getByText("me@example.test")).toBeInTheDocument();
  expect(screen.getByText("Asia/Ho_Chi_Minh")).toBeInTheDocument();
  expect(screen.getByText("Learner")).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Sign out" }));
  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/login");
  });
  const logout = gateway.calls.find((call) => call.path === "/api/v1/auth/logout");
  expect(logout?.key).not.toBeNull();
  expect(queryClient.getQueryData(["me"])).toBeNull();
  expect(queryClient.getQueryData(["devices"])).toBeUndefined();

  await act(() => router.navigate("/account"));
  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/login");
  });
  expect(router.state.location.search).toBe("?next=%2Faccount");
});

test("f13_r06_devices_list_current_paging_and_empty", async () => {
  const user = userEvent.setup();
  const devices = [
    makeDevice(1, { current: true, name: "Chrome on Linux" }),
    makeDevice(2, { name: "Phone", platform: "ios" }),
    makeDevice(3, { name: "Mystery", platform: "toaster" }),
  ];
  renderApp({ path: "/account/devices", gateway: gatewayWith(devices, 2) });
  const list = await screen.findByRole("list", { name: "Signed-in devices" });
  expect(within(list).getAllByRole("listitem")).toHaveLength(2);
  const first = within(list).getAllByRole("listitem")[0];
  expect(first).toBeDefined();
  expect(within(first as HTMLElement).getByText("This device")).toBeInTheDocument();
  expect(
    within(first as HTMLElement).getByRole("button", { name: "Sign out this device" }),
  ).toBeInTheDocument();
  expect(within(first as HTMLElement).getByText(/Nov 26, 2026, 8:30 AM/)).toBeInTheDocument();
  expect(within(list).getByRole("button", { name: "Sign out" })).toBeInTheDocument();
  expect(within(list).getByText(/iOS/)).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Load more" }));
  await waitFor(() => {
    expect(within(list).getAllByRole("listitem")).toHaveLength(3);
  });
  expect(within(list).getByText(/Other/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
});

test("f13_r06_devices_time_follows_app_language", async () => {
  const gateway = gatewayWith();
  gateway.me = { ...gateway.me, locale: "vi" };
  renderApp({ path: "/account/devices", gateway, language: "vi" });
  const list = await screen.findByRole("list", { name: viText("devices.listLabel", "account") });
  expect(within(list).getAllByText(/08:30/).length).toBeGreaterThan(0);
});

test("f13_r06_devices_sign_out_other_device", async () => {
  const user = userEvent.setup();
  const gateway = gatewayWith();
  renderApp({ path: "/account/devices", gateway });
  const list = await screen.findByRole("list", { name: "Signed-in devices" });
  const row = within(list).getByText("Chrome on Linux 2").closest("li") as HTMLElement;

  await user.click(within(row).getByRole("button", { name: "Sign out" }));
  const dialog = await screen.findByRole("dialog", { name: "Sign out this device?" });
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(gateway.calls.some((c) => c.method === "DELETE")).toBe(false);

  await user.click(within(row).getByRole("button", { name: "Sign out" }));
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", { name: "Sign out" }),
  );
  await waitFor(() => {
    expect(within(list).queryByText("Chrome on Linux 2")).not.toBeInTheDocument();
  });
  const deletes = gateway.calls.filter((c) => c.method === "DELETE");
  expect(deletes).toHaveLength(1);
  expect(deletes[0]?.key).not.toBeNull();
  expect(await screen.findByText("Chrome on Linux 2 was signed out.")).toBeInTheDocument();
});

test("f13_r06_devices_sign_out_404_means_already_signed_out", async () => {
  const user = userEvent.setup();
  const devices = [makeDevice(1, { current: true }), makeDevice(2)];
  const gateway = gatewayWith(devices);
  renderApp({ path: "/account/devices", gateway });
  const list = await screen.findByRole("list", { name: "Signed-in devices" });
  gateway.script(`DELETE /api/v1/me/devices/${makeDevice(2).id}`, {
    status: 404,
    code: "NOT_FOUND",
  });
  await user.click(
    within(within(list).getByText("Chrome on Linux 2").closest("li") as HTMLElement).getByRole(
      "button",
      { name: "Sign out" },
    ),
  );
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", { name: "Sign out" }),
  );
  expect(await screen.findByText("Chrome on Linux 2 was already signed out.")).toBeInTheDocument();
  expect(within(list).queryByText("Chrome on Linux 2")).not.toBeInTheDocument();
});

test("f13_r06_devices_sign_out_500_keeps_the_row_and_shows_trace", async () => {
  const user = userEvent.setup();
  const gateway = gatewayWith();
  renderApp({ path: "/account/devices", gateway });
  const list = await screen.findByRole("list", { name: "Signed-in devices" });
  gateway.script(`DELETE /api/v1/me/devices/${makeDevice(2).id}`, {
    status: 500,
    code: "INTERNAL",
    traceId: "trace-del",
  });
  await user.click(
    within(within(list).getByText("Chrome on Linux 2").closest("li") as HTMLElement).getByRole(
      "button",
      { name: "Sign out" },
    ),
  );
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", { name: "Sign out" }),
  );
  expect(await screen.findByText("trace-del")).toBeInTheDocument();
  expect(within(list).getByText("Chrome on Linux 2")).toBeInTheDocument();
});

test("f13_r06_devices_sign_out_this_device_acts_like_logout", async () => {
  const user = userEvent.setup();
  const { router } = renderApp({ path: "/account/devices", gateway: gatewayWith() });
  await screen.findByRole("list", { name: "Signed-in devices" });
  await user.click(screen.getByRole("button", { name: "Sign out this device" }));
  expect(await screen.findByText(/You will be signed out here/)).toBeInTheDocument();
  await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Sign out" }));
  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/login");
  });
});

test("f13_r06_devices_loading_empty_fixable_system_and_offline_states", async () => {
  const user = userEvent.setup();

  const slow = gatewayWith();
  slow.delayMs = 450;
  const first = renderApp({ path: "/account/devices", gateway: slow });
  expect(await screen.findByTestId("skeleton")).toBeInTheDocument();
  await screen.findByRole("list", { name: "Signed-in devices" });
  first.unmount();

  const empty = renderApp({ path: "/account/devices", gateway: gatewayWith([]) });
  expect(await screen.findByText("No devices are signed in.")).toBeInTheDocument();
  expect(
    within(screen.getByRole("main")).getAllByRole("link", { name: "Back to account" }),
  ).toHaveLength(1);
  empty.unmount();

  const fixable = gatewayWith();
  fixable.script(LIST, { status: 400, code: "BAD_REQUEST" });
  const third = renderApp({ path: "/account/devices", gateway: fixable });
  expect(await screen.findByText("The request was not valid.")).toBeInTheDocument();
  third.unmount();

  const system = gatewayWith();
  system.script(LIST, { status: 500, code: "INTERNAL", traceId: "trace-list" });
  const fourth = renderApp({ path: "/account/devices", gateway: system });
  expect(await screen.findByText("trace-list")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByRole("list", { name: "Signed-in devices" });
  fourth.unmount();

  const offline = gatewayWith();
  offline.script(LIST, "network");
  renderApp({ path: "/account/devices", gateway: offline });
  expect(await screen.findByText("No connection")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByRole("list", { name: "Signed-in devices" });
});

test("f13_r06_devices_retry_after_a_failed_next_page_keeps_loaded_rows", async () => {
  const user = userEvent.setup();
  const gateway = gatewayWith([makeDevice(1, { current: true }), makeDevice(2), makeDevice(3)], 2);
  renderApp({ path: "/account/devices", gateway });
  const list = await screen.findByRole("list", { name: "Signed-in devices" });
  gateway.script(LIST, "network");
  await user.click(screen.getByRole("button", { name: "Load more" }));
  expect(await screen.findByText("No connection")).toBeInTheDocument();
  expect(within(list).getAllByRole("listitem")).toHaveLength(2);
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(within(list).getAllByRole("listitem")).toHaveLength(3);
  });
});

test("f13_r06_devices_revoke_key_follows_the_device", async () => {
  const user = userEvent.setup();
  const gateway = gatewayWith();
  renderApp({ path: "/account/devices", gateway });
  const list = await screen.findByRole("list", { name: "Signed-in devices" });
  const second = `DELETE /api/v1/me/devices/${makeDevice(2).id}`;
  const third = `DELETE /api/v1/me/devices/${makeDevice(3).id}`;
  gateway.script(second, { status: 500, code: "INTERNAL" }, { status: 500, code: "INTERNAL" });
  gateway.script(third, { status: 500, code: "INTERNAL" });

  const signOut = async (name: string) => {
    const row = within(list).getByText(name).closest("li") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Sign out" }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Sign out" }),
    );
  };

  await signOut("Chrome on Linux 2");
  await waitFor(() => {
    expect(gateway.count(second)).toBe(1);
  });
  await signOut("Chrome on Linux 3");
  await waitFor(() => {
    expect(gateway.count(third)).toBe(1);
  });
  await signOut("Chrome on Linux 2");
  await waitFor(() => {
    expect(gateway.count(second)).toBe(2);
  });

  const deletes = gateway.calls.filter((c) => c.method === "DELETE");
  expect(deletes[1]?.key).not.toBe(deletes[0]?.key);
  expect(deletes[2]?.key).toBe(deletes[0]?.key);
});
