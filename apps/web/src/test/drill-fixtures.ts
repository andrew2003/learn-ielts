import { FakeGateway } from "./fake-gateway";
import type { FakeTranscript } from "./fake-learning";

export const sectionUuid = (n: number) => `0192f2a0-0000-7000-8000-0000000000b${String(n)}`;

export function transcriptOf(sectionId: string, texts: string[]): FakeTranscript {
  return {
    section_id: sectionId,
    audio: [1, 2, 3, 4].map((part) => ({
      part,
      url: `https://files.test/${sectionId}/${String(part)}.mp3`,
      expires_at: "2099-01-01T00:00:00Z",
      duration_ms: 600_000,
    })),
    sentences: texts.map((text, index) => ({
      id: `${sectionId}-s${String(index)}`,
      part: 1 + Math.floor(index / 2),
      index,
      text,
      speaker: null,
      start_ms: index * 5000,
      end_ms: index * 5000 + 4000,
      question_numbers: [],
      words: [],
    })),
  };
}

export interface DrillSection {
  texts: string[];
  source?: string;
  accent?: { value: string; source: "user" | "ai" | "import" };
  refusal?: { status: number; code: string };
  /** `false` for a lesson whose audio is not made yet. */
  audio?: boolean;
}

/** A learner whose Listening tests each hold one section with these sentences. */
export function drillGateway(sections: DrillSection[]): FakeGateway {
  const gateway = new FakeGateway({ signedIn: true });
  for (const [at, spec] of sections.entries()) {
    const id = sectionUuid(at + 1);
    gateway.content.addTest(
      gateway.me.id,
      { title: `Section ${String(at + 1)}`, source: spec.source ?? "user_upload" },
      {
        sections: [
          {
            id,
            skill: "listening",
            complete: true,
            exam_allowed: true,
            reasons: [],
            parts: [1, 2, 3].map((part) => ({
              part,
              context: null,
              accent: spec.accent ?? null,
            })),
          },
        ],
      },
    );
    const transcript = transcriptOf(id, spec.texts);
    gateway.learning.transcripts.set(
      id,
      spec.audio === false ? { ...transcript, audio: [] } : transcript,
    );
    if (spec.refusal !== undefined) {
      gateway.learning.transcriptFailures.set(id, spec.refusal);
    }
  }
  return gateway;
}

export const NUMBER_SENTENCES = [
  "The fee is 25 pounds",
  "Room 14 is upstairs",
  "We have 30 seats",
  "It lasts 45 minutes",
];
