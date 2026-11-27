import { i18n } from "../i18n/setup";

/** The Vietnamese text of a key, read from the locale files so tests carry no literal copy of it. */
export function viText(
  key: string,
  namespace: string,
  values: Record<string, string | number> = {},
): string {
  return i18n.getFixedT("vi", namespace)(key, values);
}
