import { expect, test } from "vitest";

import indexHtml from "../../index.html?raw";
import { APP_NAME } from "./app-name";

test("index_html_is_ready_for_the_app", () => {
  const page = new DOMParser().parseFromString(indexHtml, "text/html");

  expect(page.title).toBe(APP_NAME);
  expect(page.documentElement.lang).toBe("en");
  const roots = page.querySelectorAll("#root");
  expect(roots).toHaveLength(1);
  expect(roots[0]?.childNodes).toHaveLength(0);
});
