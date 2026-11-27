import { Table } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import {
  EXTENSIONS,
  MAX_AUDIO_MINUTES,
  MAX_FILES_PER_IMPORT,
  MAX_PAGES,
  SIZE_LIMITS_BYTES,
  formatBytes,
} from "./upload/limits";
import type { FileClass } from "./upload/limits";

const ORDER: readonly FileClass[] = ["pdf", "audio", "image", "word"];

export function LimitsPanel() {
  const { t } = useTranslation("import");
  return (
    <section aria-labelledby="import-limits">
      <h2 id="import-limits">{t("limits.title")}</h2>
      <Table
        caption={t("limits.caption")}
        regionLabel={t("limits.region")}
        columns={[
          { key: "kind", header: t("limits.kind") },
          { key: "size", header: t("limits.size") },
          { key: "extensions", header: t("limits.extensions") },
        ]}
        rows={ORDER.map((kind) => ({
          id: kind,
          cells: {
            kind: t(`limits.${kind}`),
            size: formatBytes(SIZE_LIMITS_BYTES[kind]),
            extensions: EXTENSIONS[kind].map((extension) => `.${extension}`).join(" "),
          },
        }))}
      />
      <p>{t("limits.maxFiles", { count: MAX_FILES_PER_IMPORT })}</p>
      <p>{t("limits.afterUpload", { pages: MAX_PAGES, minutes: MAX_AUDIO_MINUTES })}</p>
    </section>
  );
}
