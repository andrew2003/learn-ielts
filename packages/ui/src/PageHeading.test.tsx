import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";

import { PageHeading } from "./PageHeading";

test("page_heading_renders_level_one", () => {
  render(<PageHeading>Welcome</PageHeading>);

  expect(screen.getByRole("heading", { level: 1, name: "Welcome" })).toBeInTheDocument();
});
