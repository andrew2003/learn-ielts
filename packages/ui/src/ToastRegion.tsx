import { useCallback, useEffect, useRef, useState } from "react";
import type { KeyboardEvent, ReactNode } from "react";

import { Button } from "./Button";
import { Icon } from "./Icon";

export interface ToastItem {
  id: string;
  content: ReactNode;
}

export const TOAST_DURATION_MS = 8000;

export interface ToastRegionProps {
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
  closeLabel: string;
  durationMs?: number;
}

export function ToastRegion({
  toasts,
  onDismiss,
  closeLabel,
  durationMs = TOAST_DURATION_MS,
}: ToastRegionProps) {
  return (
    <div className="ui-toast-region" role="status" aria-live="polite">
      <ul className="ui-toast-list">
        {toasts.map((toast) => (
          <Toast
            key={toast.id}
            toast={toast}
            onDismiss={onDismiss}
            closeLabel={closeLabel}
            durationMs={durationMs}
          />
        ))}
      </ul>
    </div>
  );
}

interface ToastProps {
  toast: ToastItem;
  onDismiss: (id: string) => void;
  closeLabel: string;
  durationMs: number;
}

function Toast({ toast, onDismiss, closeLabel, durationMs }: ToastProps) {
  const remaining = useRef(durationMs);
  const startedAt = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const holds = useRef(0);
  const { id } = toast;

  const start = useCallback(() => {
    startedAt.current = Date.now();
    timer.current = setTimeout(() => {
      onDismiss(id);
    }, remaining.current);
  }, [id, onDismiss]);

  const stop = useCallback(() => {
    if (timer.current !== null) {
      clearTimeout(timer.current);
      timer.current = null;
      remaining.current = Math.max(0, remaining.current - (Date.now() - startedAt.current));
    }
  }, []);

  useEffect(() => {
    start();
    return stop;
  }, [start, stop]);

  const hold = () => {
    holds.current += 1;
    stop();
  };
  const release = () => {
    holds.current = Math.max(0, holds.current - 1);
    if (holds.current === 0 && timer.current === null) {
      start();
    }
  };
  const handleKeyDown = (event: KeyboardEvent<HTMLLIElement>) => {
    if (event.key === "Escape") {
      onDismiss(id);
    }
  };

  return (
    <li
      className="ui-toast"
      onMouseEnter={hold}
      onMouseLeave={release}
      onFocus={hold}
      onBlur={release}
      onKeyDown={handleKeyDown}
    >
      <span>{toast.content}</span>
      <Button
        variant="secondary"
        aria-label={closeLabel}
        onClick={() => {
          onDismiss(id);
        }}
      >
        <Icon name="close" />
      </Button>
    </li>
  );
}

export interface ToastController {
  toasts: ToastItem[];
  push: (content: ReactNode) => string;
  dismiss: (id: string) => void;
}

export function useToasts(): ToastController {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const counter = useRef(0);
  const push = useCallback((content: ReactNode) => {
    counter.current += 1;
    const id = `toast-${String(counter.current)}`;
    setToasts((current) => [...current, { id, content }]);
    return id;
  }, []);
  const dismiss = useCallback((id: string) => {
    setToasts((current) => current.filter((toast) => toast.id !== id));
  }, []);
  return { toasts, push, dismiss };
}
