import { ToastRegion, useToasts } from "@learn-ielts/ui";
import { createContext, useContext, useMemo } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

const ToastContext = createContext<((message: string) => void) | null>(null);

export function ToastProvider({ children }: { children: ReactNode }) {
  const { t } = useTranslation("app");
  const { toasts, push, dismiss } = useToasts();
  const show = useMemo(
    () => (message: string) => {
      push(message);
    },
    [push],
  );
  return (
    <ToastContext value={show}>
      {children}
      <ToastRegion toasts={toasts} onDismiss={dismiss} closeLabel={t("toast.close")} />
    </ToastContext>
  );
}

export function useToast(): (message: string) => void {
  const value = useContext(ToastContext);
  if (value === null) {
    throw new Error("useToast needs a ToastProvider above it.");
  }
  return value;
}
