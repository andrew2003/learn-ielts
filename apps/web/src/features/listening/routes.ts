import type { DrillKind } from "./drills/extract";

export const sentenceToolPath = (sectionId: string): string => `/listening/sections/${sectionId}`;

export const shadowingPath = (sectionId: string, sentenceId?: string): string =>
  `/listening/sections/${sectionId}/shadowing${
    sentenceId === undefined ? "" : `?sentence=${encodeURIComponent(sentenceId)}`
  }`;

export const dictationPath = (sectionId: string, sentenceId?: string): string =>
  `/listening/sections/${sectionId}/dictation${
    sentenceId === undefined ? "" : `?sentence=${encodeURIComponent(sentenceId)}`
  }`;

export const drillPath = (kind: DrillKind): string => `/listening/drills/${kind}`;
