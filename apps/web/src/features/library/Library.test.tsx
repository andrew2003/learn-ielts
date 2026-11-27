import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { renderApp } from "../../test/render-app";

function gatewayWithTests() {
  const gateway = new FakeGateway({ signedIn: true });
  return { gateway, me: gateway.me.id };
}

test("f01_r01_library_lists_tests_with_labels", async () => {
  const { gateway, me } = gatewayWithTests();
  gateway.content.addTest(me, {
    title: "Cambridge 19 Test 1",
    labels: ["private", "incomplete", "ai_answers", "brand_new_label"],
    source: "mystery_source",
  });
  gateway.content.addTest(me, { title: "AI made", source: "ai_made", labels: [] });
  const { container } = renderApp({ path: "/library", gateway, language: "en" });
  const list = await screen.findByRole("list", { name: "Tests" });
  const first = within(list).getByRole("link", { name: "Cambridge 19 Test 1" }).closest("li");
  const row = within(first as HTMLElement);
  expect(row.getByText("Private")).toBeInTheDocument();
  expect(row.getByText("Incomplete")).toBeInTheDocument();
  expect(row.getByText("AI answers")).toBeInTheDocument();
  expect(row.getAllByText("Other")).toHaveLength(2);
  const ai = within(list).getByRole("link", { name: "AI made" }).closest("li");
  expect(within(ai as HTMLElement).getByText("AI-written")).toBeInTheDocument();
  expect(await violationsIn(container)).toEqual([]);
});

test("f01_r21_library_does_not_limit_the_number_of_tests", async () => {
  const { gateway, me } = gatewayWithTests();
  for (let i = 0; i < 200; i += 1) {
    gateway.content.addTest(me, { title: `Test number ${String(i)}` });
  }
  renderApp({ path: "/library", gateway, language: "en" });
  const user = userEvent.setup();
  const list = await screen.findByRole("list", { name: "Tests" });
  for (let page = 0; page < 9; page += 1) {
    await user.click(await screen.findByRole("button", { name: "Load more" }));
    await waitFor(() => {
      expect(within(list).getAllByRole("listitem").length).toBe(Math.min(200, 20 * (page + 2)));
    });
  }
  expect(within(list).getAllByRole("listitem")).toHaveLength(200);
  expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  expect(screen.queryByText(/limit/i)).toBeNull();
});

test("f01_r01_library_filters_live_in_the_url", async () => {
  const { gateway, me } = gatewayWithTests();
  gateway.content.addTest(me, { title: "Cam listening", skills: ["listening"] });
  gateway.content.addTest(me, { title: "Cam reading", skills: ["reading"] });
  gateway.content.addTest(me, { title: "Other", skills: ["listening"] });
  const { router } = renderApp({ path: "/library", gateway, language: "en" });
  const user = userEvent.setup();
  await screen.findByRole("list", { name: "Tests" });
  await user.selectOptions(screen.getByLabelText("Skill"), "listening");
  await user.type(screen.getByLabelText("Search by title"), "cam");
  await waitFor(() => {
    expect(router.state.location.search).toBe("?skill=listening&q=cam");
  });
  await waitFor(() => {
    expect(
      within(screen.getByRole("list", { name: "Tests" })).getAllByRole("listitem"),
    ).toHaveLength(1);
  });
  const queries = gateway.content.listTestQueries;
  expect(queries.filter((query) => query.includes("q="))).toHaveLength(1);
  expect(queries.filter((query) => query.includes("q=cam"))).toHaveLength(1);
});

test("f01_r01_library_reload_keeps_filters_and_no_result_offers_clear", async () => {
  const { gateway, me } = gatewayWithTests();
  gateway.content.addTest(me, { title: "Alpha" });
  renderApp({ path: "/library?skill=writing&q=zzz", gateway, language: "en" });
  expect(await screen.findByText("No test matches.")).toBeInTheDocument();
  expect(screen.getByLabelText("Skill")).toHaveValue("writing");
  expect(screen.getByLabelText("Search by title")).toHaveValue("zzz");
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(await screen.findByRole("link", { name: "Alpha" })).toBeInTheDocument();
});

test("f01_r01_library_states_empty_and_error", async () => {
  const empty = renderApp({ path: "/library", language: "en" });
  expect(await screen.findByText("No test yet. Add one to start.")).toBeInTheDocument();
  expect(await violationsIn(empty.container)).toEqual([]);
  empty.unmount();
  const gateway = new FakeGateway({ signedIn: true });
  gateway.script("GET /api/v1/tests", { status: 500, code: "INTERNAL" });
  const failing = renderApp({ path: "/library", gateway, language: "en" });
  expect(await screen.findByText("Sorry, something went wrong on our side.")).toBeInTheDocument();
  expect(await violationsIn(failing.container)).toEqual([]);
});

test("f01_r05_incomplete_test_shows_label_and_locked_exam_with_reason", async () => {
  const { gateway, me } = gatewayWithTests();
  const record = gateway.content.addTest(
    me,
    { title: "Half test", labels: ["private", "incomplete"] },
    {
      sections: [
        {
          id: "0192f2a0-0000-7000-8000-0000000000a2",
          skill: "listening",
          complete: false,
          exam_allowed: false,
          reasons: ["MISSING_ANSWERS"],
        },
        {
          id: "0192f2a0-0000-7000-8000-0000000000a3",
          skill: "reading",
          complete: true,
          exam_allowed: true,
          reasons: [],
        },
      ],
    },
  );
  const { container } = renderApp({
    path: `/library/tests/${record.summary.id}`,
    gateway,
    language: "en",
  });
  expect(await screen.findByRole("heading", { level: 1, name: "Half test" })).toBeInTheDocument();
  expect(screen.getAllByText("Incomplete").length).toBeGreaterThanOrEqual(2);
  const buttons = screen.getAllByRole("button", { name: "Take as an exam" });
  const [listening] = buttons;
  expect(listening).toHaveAttribute("aria-disabled", "true");
  const reasonId = listening?.getAttribute("aria-describedby") ?? "";
  expect(document.getElementById(reasonId)).toHaveTextContent("Some answers are missing.");
  expect(screen.getByText("Some answers are missing.")).toBeVisible();
  const user = userEvent.setup();
  await user.click(listening as HTMLElement);
  expect(
    screen.getByText("You can still practise the sections that are complete."),
  ).toBeInTheDocument();
  expect(await violationsIn(container)).toEqual([]);
});

test("f01_r05_unknown_reason_has_a_generic_text", async () => {
  const { gateway, me } = gatewayWithTests();
  const record = gateway.content.addTest(
    me,
    {},
    {
      sections: [
        {
          id: "0192f2a0-0000-7000-8000-0000000000a4",
          skill: "writing",
          complete: false,
          exam_allowed: false,
          reasons: ["SOMETHING_NEW"],
        },
      ],
    },
  );
  renderApp({ path: `/library/tests/${record.summary.id}`, gateway, language: "en" });
  expect(
    await screen.findByText("This section cannot be taken as an exam yet."),
  ).toBeInTheDocument();
});

test("f01_r20_exam_button_locked_until_the_room_exists", async () => {
  const { gateway, me } = gatewayWithTests();
  const record = gateway.content.addTest(me, {});
  renderApp({ path: `/library/tests/${record.summary.id}`, gateway, language: "en" });
  const button = await screen.findByRole("button", { name: "Take as an exam" });
  expect(button).toHaveAttribute("aria-disabled", "true");
  expect(screen.getByText("The exam room opens in a later update.")).toBeInTheDocument();
});

test("f01_r01_withdrawn_and_other_user_tests", async () => {
  const { gateway, me } = gatewayWithTests();
  const gone = gateway.content.addTest(me, { title: "Gone" });
  gone.gone = true;
  const first = renderApp({ path: `/library/tests/${gone.summary.id}`, gateway, language: "en" });
  expect(await screen.findByText("This test was withdrawn.")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Back to the library" })).toHaveAttribute(
    "href",
    "/library",
  );
  first.unmount();
  const theirs = gateway.content.addTest("someone-else", { title: "Theirs" });
  renderApp({ path: `/library/tests/${theirs.summary.id}`, gateway, language: "en" });
  expect(await screen.findByText("We could not find this page.")).toBeInTheDocument();
  expect(screen.queryByText(/not allowed/i)).toBeNull();
});

test("f01_r01_test_set_page_lists_its_tests", async () => {
  const { gateway, me } = gatewayWithTests();
  const a = gateway.content.addTest(me, { title: "Set test A" });
  const b = gateway.content.addTest(me, { title: "Set test B" });
  const setId = gateway.content.addTestSet(me, { title: "Cambridge 19" }, [
    a.summary.id,
    b.summary.id,
  ]);
  renderApp({ path: "/library", gateway, language: "en" });
  const link = await screen.findByRole("link", { name: "Cambridge 19" });
  expect(link).toHaveAttribute("href", `/library/sets/${setId}`);
  expect(screen.getByText(/2 tests/)).toBeInTheDocument();
  const user = userEvent.setup();
  await user.click(link);
  expect(
    await screen.findByRole("heading", { level: 1, name: "Cambridge 19" }),
  ).toBeInTheDocument();
  const list = screen.getByRole("list", { name: "Tests" });
  expect(within(list).getByRole("link", { name: "Set test A" })).toHaveAttribute(
    "href",
    `/library/tests/${a.summary.id}`,
  );
  expect(within(list).getAllByRole("listitem")).toHaveLength(2);
});
