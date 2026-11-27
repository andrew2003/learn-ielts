import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { FakeGateway } from "../../test/fake-gateway";
import { fileOf, renderImport, setUploadServices } from "../../test/upload-harness";
import { renderApp } from "../../test/render-app";

afterEach(() => {
  setUploadServices(null);
  Object.defineProperty(navigator, "onLine", { value: true, configurable: true });
});

const AUDIO = [
  {
    file_id: "0192f3c0-0000-7000-8000-0000000000a1",
    filename: "t1_audio1.mp3",
    duration_ms: 61000,
    test: 1,
    part: 1,
    origin: "suggested" as const,
  },
  {
    file_id: "0192f3c0-0000-7000-8000-0000000000a2",
    filename: "intro.mp3",
    test: null,
    part: null,
    origin: "none" as const,
  },
];

test("t1_43_all_screens_axe_clean_in_every_state", async () => {
  for (const language of ["en", "vi"] as const) {
    const gateway = new FakeGateway({ signedIn: true });
    const me = gateway.me.id;
    const book = gateway.content.addImport(me, {
      kind: "book",
      state: "tests_detected",
      steps: [
        { name: "checked", status: "done" },
        { name: "tests_detected", status: "failed", code: "TIMEOUT", retryable: true },
        {
          name: "transcribed",
          status: "done",
          parts: [
            { part: 1, status: "done" },
            { part: 2, status: "failed", code: "STT_FAILED" },
          ],
        },
      ],
    });
    gateway.content.detected.set(book.id, [
      { n: 1, printed_page: 10, skills: ["listening"], audio_matched: true },
      { n: 2, printed_page: 30, skills: ["reading"], audio_matched: false },
    ]);
    gateway.content.audioMaps.set(book.id, { confirmed: false, items: AUDIO });
    const test = gateway.content.addTest(
      me,
      { title: "Cam 19", labels: ["private", "incomplete"] },
      {
        sections: [
          {
            id: "0192f2a0-0000-7000-8000-0000000000a1",
            skill: "listening",
            complete: false,
            exam_allowed: false,
            reasons: ["MISSING_AUDIO"],
          },
        ],
      },
    );
    const setId = gateway.content.addTestSet(me, { title: "Cambridge" }, [test.summary.id]);
    const paths: [string, RegExp | string][] = [
      ["/library", "Cam 19"],
      [`/library/tests/${test.summary.id}`, "Cam 19"],
      [`/library/sets/${setId}`, "Cambridge"],
      [`/import/${book.id}`, ""],
    ];
    for (const [path, text] of paths) {
      const view = renderApp({ path, gateway, language, theme: "dark", fontScale: 130 });
      await waitFor(() => {
        expect(view.container.querySelector("main")?.textContent ?? "").not.toBe("");
      });
      if (text !== "") {
        await screen.findAllByText(text);
      } else {
        await screen.findAllByRole("checkbox");
        await screen.findAllByRole("table");
      }
      expect(await violationsIn(view.container)).toEqual([]);
      view.unmount();
    }
  }
});

test("t1_43_import_page_axe_clean_with_rows_in_each_state", async () => {
  const gateway = new FakeGateway({ signedIn: true });
  gateway.content.joinScripts.set("bad.mp3", [{ status: 422, code: "FILE_CORRUPT" }]);
  const view = renderImport({ gateway, theme: "dark", fontScale: 130 });
  const user = userEvent.setup({ applyAccept: false });
  await user.upload(await screen.findByLabelText("Choose files"), [
    fileOf("ok.mp3", 10),
    fileOf("bad.mp3", 20),
    fileOf("x.exe", 5),
  ]);
  await screen.findByText("1 ready, 2 failed");
  expect(await violationsIn(view.container)).toEqual([]);
});

test("t1_43_import_page_offline_state_shows_the_banner", async () => {
  Object.defineProperty(navigator, "onLine", { value: false, configurable: true });
  const view = renderImport({});
  expect(await screen.findByText(/offline/i)).toBeInTheDocument();
  expect(await violationsIn(view.container)).toEqual([]);
});
