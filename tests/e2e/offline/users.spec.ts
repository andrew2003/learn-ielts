import { expect, test } from "@playwright/test";

import { CODE_BUDGET, CodeBudget, uniqueEmail } from "../src/users";

test("f10_r03_budget_stops_the_twenty_first_code", () => {
  const budget = new CodeBudget(CODE_BUDGET);
  for (let asked = 1; asked <= 20; asked += 1) {
    budget.take();
  }
  expect(CODE_BUDGET).toBe(20);
  expect(() => {
    budget.take();
  }).toThrow(/budget/i);
});

test("f10_r03_budget_is_shared_through_its_store", () => {
  let stored = 0;
  const store = {
    read: () => stored,
    write: (value: number) => {
      stored = value;
    },
  };
  new CodeBudget(2, store).take();
  new CodeBudget(2, store).take();
  expect(() => {
    new CodeBudget(2, store).take();
  }).toThrow(/budget/i);
});

test("f10_r03_test_emails_use_the_reserved_test_domain_and_differ", () => {
  const first = uniqueEmail("alpha");
  const second = uniqueEmail("alpha");
  expect(first).toMatch(/^e2e-alpha-[0-9a-f]{8}@example\.test$/);
  expect(second).toMatch(/^e2e-alpha-[0-9a-f]{8}@example\.test$/);
  expect(first).not.toBe(second);
});
