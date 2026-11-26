import { useEffect, useState } from "react";

import { Button } from "../Button";
import { VisuallyHidden } from "../VisuallyHidden";

export const SKELETON_DELAY_MS = 300;
export const RETRY_DELAY_MS = 10_000;

export interface LoadingStateProps {
  label: string;
  retryLabel: string;
  onRetry?: () => void;
  page?: boolean;
  skeletonDelayMs?: number;
  retryDelayMs?: number;
}

export function LoadingState({
  label,
  retryLabel,
  onRetry,
  page = false,
  skeletonDelayMs = SKELETON_DELAY_MS,
  retryDelayMs = RETRY_DELAY_MS,
}: LoadingStateProps) {
  const [showSkeleton, setShowSkeleton] = useState(false);
  const [showRetry, setShowRetry] = useState(false);

  useEffect(() => {
    const first = setTimeout(() => {
      setShowSkeleton(true);
    }, skeletonDelayMs);
    const second = setTimeout(() => {
      setShowRetry(true);
    }, retryDelayMs);
    return () => {
      clearTimeout(first);
      clearTimeout(second);
    };
  }, [skeletonDelayMs, retryDelayMs]);

  return (
    <div
      className={page ? "ui-state ui-state--page" : "ui-state"}
      role="status"
      aria-busy="true"
      data-state="loading"
    >
      {showSkeleton ? (
        <div className="ui-skeleton" data-testid="skeleton">
          <div className="ui-skeleton__line" />
          <div className="ui-skeleton__line" />
          <div className="ui-skeleton__line" />
          <VisuallyHidden>{label}</VisuallyHidden>
        </div>
      ) : null}
      {showRetry && onRetry !== undefined ? <Button onClick={onRetry}>{retryLabel}</Button> : null}
    </div>
  );
}
