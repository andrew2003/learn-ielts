import { Button, Icon } from "@learn-ielts/ui";
import type { ReactNode } from "react";
import { Link } from "react-router";

import { FocusedHeading } from "../vocab/FocusedHeading";

export type OutcomeKind = "right" | "almost" | "wrong" | "timeout";

const ICONS = { right: "success", almost: "warning", wrong: "error", timeout: "error" } as const;

/** The progress line of a round, for example "Question 3 of 8". */
export function RoundProgress({ text }: { text: string }) {
  return <p>{text}</p>;
}

/** The outcome of one answer: an icon and words, never colour alone. */
export function OutcomeLine({ outcome, label }: { outcome: OutcomeKind; label: string }) {
  return (
    <p role="status" className="vocab-row">
      <Icon name={ICONS[outcome]} />
      <strong>{label}</strong>
    </p>
  );
}

export interface RoundSummaryProps {
  heading: string;
  /** Shown above the heading, for example the sync status. */
  before?: ReactNode;
  children?: ReactNode;
  again: { label: string; onClick: () => void };
  back: { label: string; to: string };
  /** More links after the back link. */
  links?: ReactNode;
}

/** The end of a round: the heading takes focus, then the score, "play again" and the way back. */
export function RoundSummary({ heading, before, children, again, back, links }: RoundSummaryProps) {
  return (
    <div className="vocab-stack">
      {before}
      <FocusedHeading>{heading}</FocusedHeading>
      {children}
      <div className="vocab-row">
        <Button onClick={again.onClick}>{again.label}</Button>
        <Link className="vocab-tap" to={back.to}>
          {back.label}
        </Link>
        {links}
      </div>
    </div>
  );
}
