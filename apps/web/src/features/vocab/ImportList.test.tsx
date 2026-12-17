import { fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, test } from "vitest";

import { violationsIn } from "../../test/a11y";
import { en, heading, open, signedIn } from "../../test/vocab-harness";

const PATH = "/vocabulary/words/import";
const PREVIEW = "POST /api/v1/cards/imports";
const row = (
  n: number,
  headword: string | null,
  meaning: string | null,
  status: "new" | "dup" | "error",
  code: string | null = null,
) => ({ n, headword, meaning_vi: meaning, status, code });

const FIRST = [
  row(1, "term", "thuat ngu", "new"),
  row(2, "gallery", null, "dup", "ALREADY_SAVED"),
  row(3, null, "nghia", "error", "EMPTY_WORD"),
  row(4, 'say "hi"', null, "new"),
];

const text = () => screen.getByRole("textbox", { name: en("import.text") });
const button = (name: string) => screen.getByRole("button", { name });
const save = (count: number) => button(en("import.save", { count }));
const include = (n: number) => screen.getByRole("checkbox", { name: en("import.include", { n }) });
const word = (n: number) => screen.getByRole("textbox", { name: en("import.word", { n }) });
const meaning = (n: number) => screen.getByRole("textbox", { name: en("import.meaning", { n }) });

async function preview(user: ReturnType<typeof userEvent.setup>, list = "term\ngallery") {
  await user.type(await screen.findByRole("textbox", { name: en("import.text") }), list);
  await user.click(button(en("import.preview")));
  await screen.findByRole("textbox", { name: en("import.word", { n: 1 }) });
}

test("My words offers the import, also when it is empty", async () => {
  open("/vocabulary/words");
  await screen.findByText(en("list.empty"));
  expect(screen.getByRole("link", { name: en("import.button") })).toHaveAttribute("href", PATH);
});

describe("preview", () => {
  test("f07_r01_rows_are_edited_in_bulk_then_saved", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.previews = [
      FIRST,
      [
        row(1, "terms", "thuat ngu", "new"),
        row(2, "gallery", null, "dup", "ALREADY_SAVED"),
        row(3, "museum", "nghia", "new"),
        row(4, 'say "hi"', null, "new"),
      ],
    ];
    const view = open(PATH, gateway);
    await preview(user);
    expect(gateway.vocabulary.imports[0]).toEqual({ kind: "paste", text: "term\ngallery" });
    expect(screen.getByText(en("import.counts", { created: 2, dup: 1, error: 1 }))).toBeVisible();
    expect(screen.getByText(en("import.reason.EMPTY_WORD"))).toBeVisible();
    expect(include(3)).toBeDisabled();
    expect(include(3)).not.toBeChecked();
    expect(include(2)).toBeChecked();
    expect(await violationsIn(view.container)).toEqual([]);

    await user.type(word(1), "s");
    await user.type(word(3), "museum");
    expect(screen.queryByRole("button", { name: en("import.save", { count: 3 }) })).toBeNull();
    await user.click(button(en("import.leaveDup")));
    expect(include(2)).not.toBeChecked();
    await user.click(button(en("import.check")));
    await waitFor(() => {
      expect(include(3)).toBeChecked();
    });
    expect(gateway.vocabulary.imports[1]).toEqual({
      kind: "csv",
      text: [
        "word,meaning",
        '"terms","thuat ngu"',
        '"gallery",""',
        '"museum","nghia"',
        '"say ""hi""",""',
        "",
      ].join("\n"),
    });
    expect(include(2)).not.toBeChecked();
    await user.click(save(3));
    expect(
      await screen.findByText(en("import.done", { created: 2, merged: 1, skipped: 1 })),
    ).toBeVisible();
    expect(gateway.vocabulary.commits).toHaveLength(1);
    expect(gateway.vocabulary.commits[0]?.body).toEqual({ skip_rows: [2] });
    expect(screen.getByRole("link", { name: en("toWords") })).toBeVisible();
  });

  test("f07_r01_an_unedited_problem_row_stays_out", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.previews = [
      [row(1, "cut", null, "error", "WORD_TOO_LONG"), row(2, "other", null, "new")],
      [row(1, "cut", null, "new"), row(2, "others", null, "new")],
    ];
    open(PATH, gateway);
    await preview(user);
    await user.type(word(2), "s");
    await user.click(button(en("import.check")));
    await screen.findByRole("button", { name: en("import.save", { count: 1 }) });
    expect(include(1)).not.toBeChecked();
    expect(include(1)).toBeDisabled();
    await user.click(button(en("import.includeAll")));
    expect(include(1)).not.toBeChecked();
    await user.click(save(1));
    await waitFor(() => {
      expect(gateway.vocabulary.commits[0]?.body).toEqual({ skip_rows: [1] });
    });
  });

  // The server sends back its cut copy of a too long cell; only retyping that cell brings it back.
  test.each([
    ["MEANING_TOO_LONG", meaning, word],
    ["WORD_TOO_LONG", word, meaning],
  ])(
    "f07_r01_an_unedited_problem_row_stays_out: %s waits for its own cell",
    async (code, cutCell, otherCell) => {
      const user = userEvent.setup();
      const gateway = signedIn();
      const fine = (n: number) => [row(n, "a", "b", "new")];
      gateway.vocabulary.previews = [
        [row(1, "cut", "short", "error", code)],
        fine(1),
        fine(1),
        fine(1),
      ];
      open(PATH, gateway);
      await preview(user);
      for (const typed of ["s", "t"]) {
        await user.type(otherCell(1), typed);
        await user.click(button(en("import.check")));
        await waitFor(() => {
          expect(screen.queryByRole("button", { name: en("import.check") })).toBeNull();
        });
        expect(include(1)).toBeDisabled();
        expect(include(1)).not.toBeChecked();
        expect(screen.getByText(en(`import.reason.${code}`))).toBeVisible();
        expect(save(0)).toBeDisabled();
      }
      await user.type(cutCell(1), "er");
      await user.click(button(en("import.check")));
      await screen.findByRole("button", { name: en("import.save", { count: 1 }) });
      expect(include(1)).toBeChecked();
      expect(screen.queryByText(en(`import.reason.${code}`))).toBeNull();
    },
  );

  test("f07_r01_an_unedited_problem_row_stays_out: both cells cut wait for both", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    // Only the first fault of a row is named; a meaning cut at its limit can lose a final space.
    gateway.vocabulary.previews = [
      [row(1, "cut", "m".repeat(499), "error", "WORD_TOO_LONG")],
      [row(1, "cuts", "m", "new")],
      [row(1, "cuts", "m", "new")],
    ];
    open(PATH, gateway);
    await preview(user);
    await user.type(word(1), "s");
    await user.click(button(en("import.check")));
    expect(await screen.findByText(en("import.reason.MEANING_TOO_LONG"))).toBeVisible();
    expect(include(1)).not.toBeChecked();
    await user.clear(meaning(1));
    await user.type(meaning(1), "m");
    await user.click(button(en("import.check")));
    await screen.findByRole("button", { name: en("import.save", { count: 1 }) });
    expect(include(1)).toBeChecked();
  });

  test("f07_r01_a_long_meaning_stays_cut", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    // The server named the empty word, and sent back its cut copy of the 1200-character meaning.
    gateway.vocabulary.previews = [
      [row(1, null, "m".repeat(499), "error", "EMPTY_WORD")],
      [row(1, "typed", "m", "new")],
    ];
    open(PATH, gateway);
    await preview(user);
    await user.type(word(1), "typed");
    await user.click(button(en("import.check")));
    expect(await screen.findByText(en("import.reason.MEANING_TOO_LONG"))).toBeVisible();
    expect(include(1)).not.toBeChecked();
    expect(save(0)).toBeDisabled();
  });

  test("rows cannot be typed in while they are checked", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.previews = [[row(1, "a", null, "new")], [row(1, "ab", null, "new")]];
    open(PATH, gateway);
    await preview(user);
    await user.type(word(1), "b");
    gateway.delayMs = 20;
    await user.click(button(en("import.check")));
    expect(word(1)).toHaveAttribute("readonly");
    expect(meaning(1)).toHaveAttribute("readonly");
    await screen.findByRole("button", { name: en("import.save", { count: 1 }) });
    expect(word(1)).not.toHaveAttribute("readonly");
  });

  test("emptied rows are dropped and the others keep their choice", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.previews = [
      [row(1, "a", null, "new"), row(2, "b", null, "new"), row(3, "c", null, "new")],
      [row(1, "b", null, "new"), row(2, "c", "x", "new")],
    ];
    open(PATH, gateway);
    await preview(user);
    await user.click(include(2));
    await user.clear(word(1));
    await user.type(meaning(3), "x");
    await user.click(button(en("import.check")));
    await screen.findByRole("button", { name: en("import.save", { count: 1 }) });
    expect(include(1)).not.toBeChecked();
    expect(screen.queryByRole("textbox", { name: en("import.word", { n: 3 }) })).toBeNull();
  });

  test("fifty rows are shown at a time, and only problems when asked", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.previews = [
      Array.from({ length: 60 }, (_, i) =>
        i === 55
          ? row(i + 1, null, "m", "error", "EMPTY_WORD")
          : row(i + 1, `w${String(i + 1)}`, null, "new"),
      ),
    ];
    open(PATH, gateway);
    await preview(user);
    expect(screen.getAllByRole("checkbox", { name: /Include row/ })).toHaveLength(50);
    await user.click(button(en("import.more")));
    expect(screen.getAllByRole("checkbox", { name: /Include row/ })).toHaveLength(60);
    await user.click(screen.getByRole("checkbox", { name: en("import.onlyProblems") }));
    expect(screen.getAllByRole("checkbox", { name: /Include row/ })).toHaveLength(1);
  });
});

describe("refusals", () => {
  async function chooseFile(file: File) {
    const user = userEvent.setup();
    await user.click(await screen.findByRole("radio", { name: en("import.file") }));
    await user.upload(screen.getByLabelText(en("import.fileLabel")), file);
    await user.click(button(en("import.preview")));
  }

  test("f07_r01_too_big_a_file_is_not_sent", async () => {
    const gateway = signedIn();
    open(PATH, gateway);
    await chooseFile(new File(["a".repeat(300_001)], "big.csv"));
    expect(await screen.findByText(en("import.tooLarge"))).toBeVisible();
    expect(gateway.count(PREVIEW)).toBe(0);
  });

  test("f07_r01_too_big_a_file_is_not_sent: a workbook over the limit, pasted text too", async () => {
    const gateway = signedIn();
    open(PATH, gateway);
    fireEvent.change(await screen.findByRole("textbox", { name: en("import.text") }), {
      target: { value: "a".repeat(300_001) },
    });
    fireEvent.click(button(en("import.preview")));
    expect(await screen.findByText(en("import.tooLarge"))).toBeVisible();
    await chooseFile(new File([new Uint8Array(675_001)], "big.xlsx"));
    expect(await screen.findByText(en("import.tooLarge"))).toBeVisible();
    expect(gateway.count(PREVIEW)).toBe(0);
  });

  test("a workbook is sent in base64, a text file as CSV", async () => {
    const gateway = signedIn();
    gateway.vocabulary.previews = [[row(1, "a", null, "new")]];
    const view = open(PATH, gateway);
    await chooseFile(new File([new Uint8Array([80, 75, 3, 4])], "list.xlsx"));
    await screen.findByRole("textbox", { name: en("import.word", { n: 1 }) });
    expect(gateway.vocabulary.imports[0]).toEqual({ kind: "xlsx", data_base64: "UEsDBA==" });
    view.unmount();
    open(PATH, gateway);
    await chooseFile(new File(["t\u1eeb,ngh\u0129a\na,b"], "list.txt"));
    await screen.findByRole("textbox", { name: en("import.word", { n: 1 }) });
    expect(gateway.vocabulary.imports[1]).toEqual({ kind: "csv", text: "t\u1eeb,ngh\u0129a\na,b" });
  });

  test.each([
    [413, "TOO_LARGE", "import.tooLarge"],
    [422, "TOO_MANY_ROWS", "import.tooManyRows"],
    [422, "BAD_FILE", "import.badFile"],
    [503, "UNAVAILABLE", "import.failed"],
  ])("f07_r01_too_big_a_file_is_not_sent: %i %s has its message", async (status, code, key) => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.script(PREVIEW, { status, code });
    open(PATH, gateway);
    await user.type(await screen.findByRole("textbox", { name: en("import.text") }), "a");
    await user.click(button(en("import.preview")));
    expect(await screen.findByText(en(key))).toBeVisible();
    expect(text()).toHaveValue("a");
  });

  test("an expired preview keeps the edits and a saved one says so", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.previews = [[row(1, "a", null, "new")], [row(1, "ab", null, "new")]];
    const commit = (n: number) =>
      `${PREVIEW}/0192e1b4-2a6d-7c80-8f44-6b7a9c5a000${String(n)}/commit`;
    gateway.script(commit(1), { status: 409, code: "IMPORT_EXPIRED" });
    gateway.script(commit(2), { status: 409, code: "ALREADY_COMMITTED" });
    open(PATH, gateway);
    await preview(user);
    await user.click(save(1));
    expect(await screen.findByText(en("import.expired"))).toBeVisible();
    await user.type(word(1), "b");
    await user.click(button(en("import.check")));
    await user.click(await screen.findByRole("button", { name: en("import.save", { count: 1 }) }));
    expect(await screen.findByText(en("import.committed"))).toBeVisible();
    expect(gateway.vocabulary.imports[1]).toEqual({
      kind: "csv",
      text: 'word,meaning\n"ab",""\n',
    });
  });

  test("f07_r01_too_big_a_file_is_not_sent: a double click saves once", async () => {
    const user = userEvent.setup();
    const gateway = signedIn();
    gateway.vocabulary.previews = [[row(1, "a", null, "new")]];
    open(PATH, gateway);
    await preview(user);
    gateway.delayMs = 20;
    await user.dblClick(save(1));
    await heading(en("import.title"));
    await screen.findByText(en("import.done", { created: 2, merged: 1, skipped: 1 }));
    expect(gateway.vocabulary.commits).toHaveLength(1);
  });
});
