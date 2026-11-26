import type { ReactNode } from "react";

export interface EmptyStateProps {
  message: ReactNode;
  /** Exactly one next step. */
  action?: ReactNode;
}

export function EmptyState({ message, action }: EmptyStateProps) {
  return (
    <div className="ui-state" data-state="empty">
      <p className="ui-state__title">{message}</p>
      {action}
    </div>
  );
}
