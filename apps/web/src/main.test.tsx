import { expect, test } from "vitest";

test("missing_root_element_is_reported", async () => {
  document.body.innerHTML = "";

  await expect(import("./main")).rejects.toThrow(
    "Cannot start the app: the page has no element with id 'root'.",
  );
});
