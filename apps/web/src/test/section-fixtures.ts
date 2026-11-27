import type { AudioMapItem, PreviewQuestion, SectionPreview } from "../api/content";
import type { FakeGateway } from "./fake-gateway";
import { buildPlan } from "./fake-section";
import type { AudioModel } from "./fake-section";

export const SOURCE_MS = 600_000;

export function fileIdOf(part: number): string {
  return `0192f3c0-0000-7000-8000-0000000000f${String(part)}`;
}

export function makeQuestion(
  number: number,
  extra: Partial<PreviewQuestion> = {},
): PreviewQuestion {
  return {
    number,
    part: Math.ceil(number / 10),
    question_type: "note_completion",
    prompt: `Prompt of question ${String(number)} ____`,
    answers: {
      effective: { source: "original", accepted: [`answer ${String(number)}`], group: null },
      ai: null,
      user: null,
    },
    ...extra,
  };
}

export interface FixtureOptions {
  questions?: PreviewQuestion[];
  warnings?: SectionPreview["warnings"];
  revision?: number;
  models?: Map<number, AudioModel>;
  parts?: number[];
  /** Parts that have an audio file in the audio map; all parts when left out. */
  audioParts?: number[];
}

export function makeModels(parts: number[], start = 0, end = SOURCE_MS): Map<number, AudioModel> {
  return new Map(
    parts.map((part) => [part, { sourceDuration: SOURCE_MS, start, end, silences: [] }]),
  );
}

export function makeSection(options: FixtureOptions = {}): {
  section: SectionPreview;
  models: Map<number, AudioModel>;
} {
  const parts = options.parts ?? [1, 2, 3, 4];
  const models = options.models ?? makeModels(parts);
  const questions = options.questions ?? [makeQuestion(1), makeQuestion(12)];
  const section: SectionPreview = {
    skill: "listening",
    revision: options.revision ?? 7,
    parts: parts.map((part) => {
      const model = models.get(part);
      return {
        part,
        playback: buildPlan(model ?? { sourceDuration: 0, start: 0, end: 0, silences: [] }),
        groups: [
          {
            id: `0192f3c0-0000-7000-8000-0000000000c${String(part)}`,
            kind: "note_completion",
            first_question: part * 10 - 9,
            last_question: part * 10,
            instruction: `Complete the notes for part ${String(part)}.`,
          },
        ],
      };
    }),
    questions,
    warnings: options.warnings ?? [],
  };
  return { section, models };
}

export function audioItems(parts: number[], test = 1): AudioMapItem[] {
  return parts.map((part) => ({
    file_id: fileIdOf(part),
    filename: `t${String(test)}_audio${String(part)}.mp3`,
    duration_ms: SOURCE_MS,
    test,
    part,
    origin: "confirmed",
  }));
}

/** An import in state `preview` with a section; returns its id. */
export function seedPreview(gateway: FakeGateway, options: FixtureOptions = {}): string {
  const parts = options.parts ?? [1, 2, 3, 4];
  const created = gateway.content.addImport(gateway.me.id, {
    kind: "test",
    state: "preview",
    selected_tests: [1],
    sections: { listening: { state: "ready", questions: 40 } },
  });
  const { section, models } = makeSection(options);
  gateway.content.sections.addSection(created.id, gateway.me.id, section, models);
  gateway.content.audioMaps.set(created.id, {
    confirmed: true,
    items: audioItems(options.audioParts ?? parts),
  });
  return created.id;
}
