import { describe, expect, test } from "vitest";

import type { SectionGroup } from "../../../api/content";
import {
  filterGroups,
  hidesEmptySections,
  NO_FILTERS,
  readFilters,
  serverFilters,
  writeFilters,
} from "./filters";

const group = (
  position: number,
  part: number,
  type: string | null,
  source: "user" | "ai" | "import" = "user",
): SectionGroup => ({
  position,
  part,
  first_question: position * 5 - 4,
  last_question: position * 5,
  question_type: type === null ? null : { value: type, source },
});

const GROUPS = [
  group(1, 1, "form_completion"),
  group(2, 1, "multiple_choice"),
  group(3, 2, "form_completion", "ai"),
  group(4, 2, null),
];

describe("practice filters", () => {
  test.each([
    [{ type: "", part: null }, [1, 2, 3, 4]],
    [{ type: "form_completion", part: null }, [1, 3]],
    [{ type: "", part: 2 }, [3, 4]],
    [{ type: "form_completion", part: 2 }, [3]],
    [{ type: "matching", part: null }, []],
  ])("f03_r12_groups_are_filtered_by_type_and_part_on_the_device %j", (filters, expected) => {
    expect(filterGroups(GROUPS, filters).map((g) => g.position)).toEqual(expected);
  });

  test("f03_r12_a_section_is_hidden_only_while_a_type_or_part_filter_is_on", () => {
    expect(hidesEmptySections({ type: "", part: null })).toBe(false);
    expect(hidesEmptySections({ type: "matching", part: null })).toBe(true);
    expect(hidesEmptySections({ type: "", part: 3 })).toBe(true);
  });

  test("f03_r12_the_url_round_trips_and_never_sends_an_empty_value", () => {
    const filters = {
      type: "form_completion",
      topic: "education",
      source: "official",
      done: "todo" as const,
      part: 2,
    };
    expect(readFilters(writeFilters(filters))).toEqual(filters);
    expect(serverFilters(filters)).toEqual({
      question_type: "form_completion",
      topic: "education",
      source: "official",
      done: false,
    });
    expect(serverFilters(NO_FILTERS)).toEqual({});
    expect(writeFilters(NO_FILTERS).toString()).toBe("");
    expect(readFilters(new URLSearchParams("type=nope&part=9&done=maybe"))).toEqual(NO_FILTERS);
  });
});
