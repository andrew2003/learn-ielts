export const sectionKey = (importId: string, skill: string) =>
  ["section", importId, skill] as const;
