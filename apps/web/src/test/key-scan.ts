export interface UsedKey {
  namespace: string;
  key: string;
}

const NAMESPACE = /useTranslation\(\s*["']([\w-]+)["']/;
const CALL = /(?<![\w.])t\(\s*(["'])([^"'`$]+)\1/g;
const I18N_KEY = /i18nKey=(["'])([^"'`$]+)\1/g;

/** Literal keys a source file passes to `t(...)`; keys built with `${...}` are skipped. */
export function findUsedKeys(source: string): UsedKey[] {
  const fileNamespace = NAMESPACE.exec(source)?.[1] ?? "app";
  const found: UsedKey[] = [];
  for (const match of [...source.matchAll(CALL), ...source.matchAll(I18N_KEY)]) {
    const [, , text = ""] = match;
    const colon = text.indexOf(":");
    const rest = source.slice(match.index + match[0].length, match.index + match[0].length + 120);
    const option = /^[^)]*?\bns:\s*["']([\w-]+)["']/.exec(rest)?.[1];
    found.push(
      colon > 0
        ? { namespace: text.slice(0, colon), key: text.slice(colon + 1) }
        : { namespace: option ?? fileNamespace, key: text },
    );
  }
  return found;
}

/** One sentence per key that a language file does not define. */
export function findMissingKeys(
  used: readonly UsedKey[],
  defined: Record<string, Record<string, Record<string, string>>>,
): string[] {
  const missing: string[] = [];
  for (const { namespace, key } of used) {
    for (const language of ["vi", "en"]) {
      if (defined[language]?.[namespace]?.[key] === undefined) {
        missing.push(`${namespace}:${key} is missing in ${language}`);
      }
    }
  }
  return missing;
}
