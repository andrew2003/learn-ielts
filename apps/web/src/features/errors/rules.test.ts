import { describe, expect, test } from "vitest";

import { fixTarget } from "./fix-target";
import { reasonKeys, shouldAskAboutCareless, statusKey, typeKey } from "./pattern-text";
import {
  activeSnoozes,
  DEFAULT_COUNT,
  parsePrefs,
  requestLimit,
  setErrorBookClock,
  snoozeUntil,
  now,
} from "./prefs";
import { csvFileName, toCsv } from "./trends/csv";
import { changeOf, dayLabel, percentOf, rateOf, widthOf } from "./trends/stats-text";
import { EXAMPLE_STATS } from "../../test/fake-learning";

describe("fix target", () => {
  const S = "0192e1b4-2a6d-7c80-8f44-6b7a9c0f0001";
  test.each([
    ["NOT_HEARD", S, { kind: "tool", path: `/listening/sections/${S}` }],
    ["TOO_FAST", S, { kind: "tool", path: `/listening/sections/${S}` }],
    ["NOT_IN_TIME", S, { kind: "tool", path: `/listening/sections/${S}` }],
    ["TRAP", S, { kind: "tool", path: `/listening/sections/${S}` }],
    ["SPELLING", S, { kind: "tool", path: `/listening/sections/${S}/dictation` }],
    ["NOT_HEARD", undefined, { kind: "tool", path: "/listening/learn" }],
    ["SPELLING", undefined, { kind: "tool", path: "/listening/learn" }],
    ["UNKNOWN_WORD", S, { kind: "tool", path: "/vocabulary" }],
    ["SENTENCE_STRUCTURE", S, { kind: "tool", path: "/grammar/topics" }],
    ["PARAPHRASE", S, { kind: "soon", path: "/reading" }],
    ["TFNG_CONFUSION", S, { kind: "soon", path: "/reading" }],
    ["WRONG_LOCATION", S, { kind: "soon", path: "/reading" }],
    ["OFF_TOPIC", S, { kind: "soon", path: "/writing" }],
    ["COHERENCE", S, { kind: "soon", path: "/writing" }],
    ["PRONUNCIATION", S, { kind: "soon", path: "/speaking" }],
    ["HESITATION", S, { kind: "soon", path: "/speaking" }],
    ["CARELESS", S, { kind: "note" }],
    ["SOMETHING_NEW", S, { kind: "note" }],
  ])("f09_r08_fix_target_table %s %s", (cause, section, expected) => {
    expect(fixTarget(cause, section)).toEqual(expected);
  });
});

describe("text rules", () => {
  test("f09_r10_reasons_and_status_text_table", () => {
    expect(reasonKeys(["REPEATED", "NEW_ONE", "RECENT"])).toEqual([
      "reason.REPEATED",
      "reason.RECENT",
    ]);
    expect(reasonKeys([])).toEqual([]);
    expect(statusKey("relapsed")).toBe("status.relapsed");
    expect(statusKey("brand_new")).toBe("other");
    expect(typeKey("FORM_COMPLETION")).toBe("pattern.code.FORM_COMPLETION");
    expect(typeKey("ABC-01")).toBe("other");
  });

  test.each([
    ["CARELESS", 3, undefined, true],
    ["CARELESS", 2, undefined, false],
    ["SPELLING", 9, undefined, false],
    ["CARELESS", 3, 3, false],
    ["CARELESS", 5, 3, false],
    ["CARELESS", 6, 3, true],
  ])("f09_r09_careless_rule %s %i kept %s", (cause, count, kept, expected) => {
    expect(shouldAskAboutCareless({ cause, count_7d: count }, kept)).toBe(expected);
  });
});

describe("device choices", () => {
  test("f09_r02_prefs_fall_back_to_three_on_garbage", () => {
    expect(parsePrefs(null).count).toBe(DEFAULT_COUNT);
    expect(parsePrefs("{not json").count).toBe(3);
    expect(parsePrefs('{"count":0}').count).toBe(3);
    expect(parsePrefs('{"count":11}').count).toBe(3);
    expect(parsePrefs('{"count":2.5}').count).toBe(3);
    expect(parsePrefs('{"count":7}').count).toBe(7);
    expect(parsePrefs('{"snoozed":"x","careless":[1]}')).toMatchObject({
      snoozed: {},
      careless: {},
    });
  });

  test("f09_r02_snooze_runs_out_after_a_day_by_the_injected_clock", () => {
    let time = Date.parse("2026-12-14T10:00:00Z");
    setErrorBookClock(() => time);
    const prefs = { ...parsePrefs(null), snoozed: { a: snoozeUntil(now()) } };
    expect(activeSnoozes(prefs, now())).toEqual(["a"]);
    time += 25 * 3_600_000;
    expect(activeSnoozes(prefs, now())).toEqual([]);
    setErrorBookClock(null);
    expect(requestLimit(3, 1)).toBe(4);
    expect(requestLimit(10, 95)).toBe(100);
  });
});

describe("statistics text", () => {
  test("f09_r12_rates_and_changes_never_show_nan", () => {
    expect(rateOf(25)).toEqual({ kind: "value", text: "25.0" });
    expect(rateOf(null)).toEqual({ kind: "none" });
    expect(rateOf(Number.NaN)).toEqual({ kind: "none" });
    expect(changeOf(EXAMPLE_STATS)).toEqual({ amount: "10.0", direction: "down" });
    expect(changeOf({ ...EXAMPLE_STATS, previous: null })).toBeNull();
    expect(
      changeOf({ ...EXAMPLE_STATS, totals: { ...EXAMPLE_STATS.totals, rate_per_100: null } }),
    ).toBeNull();
    expect(
      changeOf({
        ...EXAMPLE_STATS,
        previous: { answered: 10, wrong: 1, rate_per_100: 25 },
      }),
    ).toEqual({ amount: "0.0", direction: "same" });
    expect(percentOf(0.4)).toBe(40);
    expect(widthOf(5, 0)).toBe(0);
    expect(widthOf(500, 100)).toBe(100);
  });

  test.each(["Pacific/Auckland", "America/Los_Angeles"])(
    "f09_r12_day_labels_do_not_shift_with_the_zone %s",
    (zone) => {
      const before = process.env["TZ"];
      process.env["TZ"] = zone;
      expect(dayLabel("2026-12-14", "en")).toBe("Dec 14, 2026");
      process.env["TZ"] = before;
    },
  );
});

describe("csv", () => {
  test("f09_r12_csv_is_built_from_the_numbers_and_is_safe", () => {
    const text = toCsv({
      ...EXAMPLE_STATS,
      by_cause: [
        { cause: "=CMD()", count: 2, share: 0.5 },
        { cause: 'A,"B"', count: 1, share: 0.25 },
      ],
    });
    expect(text.charCodeAt(0)).toBe(0xfeff);
    const lines = text.slice(1).trimEnd().split("\r\n");
    expect(lines[0]).toBe("block,key,answered,wrong,rate_per_100");
    expect(lines).toContain("totals,all,120,30,25");
    expect(lines).toContain("skill,reading,0,0,");
    expect(lines).toContain("cause,'=CMD(),,2,");
    expect(lines).toContain('cause,"A,""B""",,1,');
    expect(lines).toContain("cause,OTHER_CAUSES,,3,");
    expect(lines).toContain("day,2026-12-14,20,4,");
    expect(csvFileName("30d", "all")).toBe("error-stats-30d-all.csv");
  });

  test("f09_r12_csv_leaves_rates_empty_without_enough_data", () => {
    const text = toCsv({ ...EXAMPLE_STATS, enough_data: false });
    expect(text).toContain("totals,all,120,30,\r\n");
  });
});
