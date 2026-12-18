import { expect, test } from "@playwright/test";

import { addDays, dueOn, msUntilSafeStart, noonOf, studyDay } from "../src/study-day";

test("f07_r03_study_day_times_cross_midnight_at_utc_plus_7", () => {
  const before = new Date("2027-03-10T16:59:00.000Z");
  const after = new Date("2027-03-10T17:01:00.000Z");
  expect(studyDay(before)).toBe("2027-03-10");
  expect(studyDay(after)).toBe("2027-03-11");

  expect(addDays("2027-03-01", -1)).toBe("2027-02-28");
  expect(addDays("2027-12-31", 1)).toBe("2028-01-01");
  expect(noonOf("2027-03-10")).toBe("2027-03-10T05:00:00.000Z");
  expect(dueOn("2027-03-11")).toBe("2027-03-10T17:00:00.000Z");

  expect(msUntilSafeStart(new Date("2027-03-10T16:54:59.000Z"))).toBe(0);
  expect(msUntilSafeStart(before)).toBe(61_000);
  expect(msUntilSafeStart(new Date("2027-03-10T17:00:00.000Z"))).toBe(0);
  expect(msUntilSafeStart(after)).toBe(0);
});
