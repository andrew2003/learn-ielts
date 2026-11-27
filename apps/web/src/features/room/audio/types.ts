import type { AttemptContent } from "../../../api/practice";

export type AttemptAudio = AttemptContent["audio"][number];

export type PartLoad =
  | { status: "waiting" }
  | { status: "loading"; percent: number }
  | { status: "ready" }
  | { status: "failed"; code: string };
