import type { ReactNode } from "react";

export type BadgeTone = "neutral" | "primary" | "ai" | "success" | "warning";

export interface BadgeProps {
  tone?: BadgeTone;
  children: ReactNode;
}

export function Badge({ tone = "neutral", children }: BadgeProps) {
  return <span className={`ui-badge ui-badge--${tone}`}>{children}</span>;
}
