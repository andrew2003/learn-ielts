/** The start time seeds a session; tests replace it. */
export const drillEnv = { now: (): number => Date.now() };
