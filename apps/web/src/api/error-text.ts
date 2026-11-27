import type { TFunction } from "i18next";

import { i18n } from "../i18n/setup";
import { ApiError } from "./errors";

/** Text comes from the error code; the server's own wording is never shown. */
export function errorText(t: TFunction, error: unknown): string {
  if (error instanceof ApiError) {
    const key = `error.${error.code}`;
    if (i18n.exists(key, { ns: "api" })) {
      return t(key, { ns: "api" });
    }
    if (error.status >= 500) {
      return t("status.5xx", { ns: "api" });
    }
    if (error.status >= 400) {
      return t("status.4xx", { ns: "api" });
    }
  }
  return t("status.other", { ns: "api" });
}

/** Text for a bare code (a failed upload row); unknown codes get the general text. */
export function codeText(t: TFunction, code: string): string {
  const key = `error.${code}`;
  return i18n.exists(key, { ns: "api" }) ? t(key, { ns: "api" }) : t("status.other", { ns: "api" });
}
