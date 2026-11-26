import { useState } from "react";
import type { ReactNode } from "react";

import { Button } from "../Button";
import { Icon } from "../Icon";

export interface ErrorStateProps {
  kind: "fixable" | "system";
  title: ReactNode;
  message?: ReactNode;
  /** Fixable errors keep what the user typed: it is passed in here and never cleared. */
  children?: ReactNode;
  traceId?: string;
  traceLabel?: string;
  copyLabel?: string;
  copiedLabel?: string;
  retryLabel?: string;
  onRetry?: () => void;
  page?: boolean;
}

export function ErrorState({
  kind,
  title,
  message,
  children,
  traceId,
  traceLabel,
  copyLabel,
  copiedLabel,
  retryLabel,
  onRetry,
  page = false,
}: ErrorStateProps) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    if (traceId === undefined) {
      return;
    }
    void navigator.clipboard.writeText(traceId).then(() => {
      setCopied(true);
    });
  };
  return (
    <div
      className={page ? "ui-state ui-state--page" : "ui-state"}
      role="alert"
      data-state={`error-${kind}`}
    >
      <p className="ui-state__title">
        <Icon name="error" /> {title}
      </p>
      {message === undefined ? null : <p>{message}</p>}
      {children}
      {kind === "system" && traceId !== undefined ? (
        <div className="ui-state__trace">
          <span>{traceLabel}</span> <code>{traceId}</code>
          <Button variant="secondary" onClick={copy}>
            <Icon name={copied ? "copied" : "copy"} size={16} />
            {copied ? copiedLabel : copyLabel}
          </Button>
        </div>
      ) : null}
      {onRetry !== undefined && retryLabel !== undefined ? (
        <Button onClick={onRetry}>{retryLabel}</Button>
      ) : null}
    </div>
  );
}
