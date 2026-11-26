import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";

import { App } from "./App";

test("app_shows_name_as_heading", () => {
  render(<App />);

  const headings = screen.getAllByRole("heading", { level: 1 });
  expect(headings).toHaveLength(1);
  expect(headings[0]).toHaveTextContent("Learn IELTS");
  expect(screen.getByRole("heading", { level: 1, name: "Learn IELTS" })).toBeInTheDocument();
});
