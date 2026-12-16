import type { SectionGroup } from "../../../api/content";

export const QUESTION_TYPES = [
  "form_completion",
  "note_completion",
  "table_completion",
  "sentence_completion",
  "multiple_choice",
  "multiple_choice_many",
  "matching",
  "map_labelling",
  "diagram_labelling",
  "short_answer",
] as const;

export const TOPICS = [
  "education",
  "work_careers",
  "technology",
  "environment",
  "health_fitness",
  "travel_tourism",
  "housing_architecture",
  "food_diet",
  "science_research",
  "history_culture",
  "arts_media",
  "transport",
  "sports_leisure",
  "business_economy",
  "society_community",
  "animals_nature",
  "language_communication",
  "shopping_money",
  "family_relationships",
  "general",
] as const;

/** `user_upload` is what the library stores for a test the learner imported. */
export const SOURCES = ["official", "user_upload", "ai_made"] as const;
export const DONE_VALUES = ["all", "done", "todo"] as const;
export const PARTS = [1, 2, 3, 4] as const;

export type DoneValue = (typeof DONE_VALUES)[number];

export interface PracticeFilters {
  type: string;
  topic: string;
  source: string;
  done: DoneValue;
  part: number | null;
}

export const NO_FILTERS: PracticeFilters = {
  type: "",
  topic: "",
  source: "",
  done: "all",
  part: null,
};

const known = (list: readonly string[], value: string | null): string =>
  value !== null && list.includes(value) ? value : "";

export function readFilters(params: URLSearchParams): PracticeFilters {
  const done = params.get("done");
  const part = Number(params.get("part"));
  return {
    type: known(QUESTION_TYPES, params.get("type")),
    topic: known(TOPICS, params.get("topic")),
    source: known(SOURCES, params.get("source")),
    done: DONE_VALUES.find((value) => value === done) ?? "all",
    part: PARTS.find((value) => value === part) ?? null,
  };
}

export function writeFilters(filters: PracticeFilters): URLSearchParams {
  const params = new URLSearchParams();
  if (filters.type !== "") {
    params.set("type", filters.type);
  }
  if (filters.topic !== "") {
    params.set("topic", filters.topic);
  }
  if (filters.source !== "") {
    params.set("source", filters.source);
  }
  if (filters.done !== "all") {
    params.set("done", filters.done);
  }
  if (filters.part !== null) {
    params.set("part", String(filters.part));
  }
  return params;
}

export interface ServerFilters {
  question_type?: string;
  topic?: string;
  source?: string;
  done?: boolean;
}

/** What the server filters; an unset filter is left out. */
export function serverFilters(filters: PracticeFilters): ServerFilters {
  return {
    ...(filters.type === "" ? {} : { question_type: filters.type }),
    ...(filters.topic === "" ? {} : { topic: filters.topic }),
    ...(filters.source === "" ? {} : { source: filters.source }),
    ...(filters.done === "all" ? {} : { done: filters.done === "done" }),
  };
}

export const isFiltering = (filters: PracticeFilters): boolean =>
  writeFilters(filters).toString() !== "";

/** The groups of a section that match the type and the part; a group with no type matches no type. */
export function filterGroups<T extends Pick<SectionGroup, "part" | "question_type">>(
  groups: readonly T[],
  filters: Pick<PracticeFilters, "type" | "part">,
): T[] {
  return groups.filter(
    (group) =>
      (filters.type === "" || group.question_type?.value === filters.type) &&
      (filters.part === null || group.part === filters.part),
  );
}

/** A section with no matching group is hidden only while a type or part filter is on. */
export const hidesEmptySections = (filters: Pick<PracticeFilters, "type" | "part">): boolean =>
  filters.type !== "" || filters.part !== null;
