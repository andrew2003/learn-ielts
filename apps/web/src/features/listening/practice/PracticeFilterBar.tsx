import { SelectField } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import { DONE_VALUES, PARTS, QUESTION_TYPES, SOURCES, TOPICS } from "./filters";
import type { PracticeFilters } from "./filters";

export interface PracticeFilterBarProps {
  filters: PracticeFilters;
  onChange: (next: PracticeFilters) => void;
}

export function PracticeFilterBar({ filters, onChange }: PracticeFilterBarProps) {
  const { t } = useTranslation("listening");
  return (
    <div className="listening-filters" role="group" aria-label={t("practice.filters")}>
      <SelectField
        label={t("practice.filterType")}
        value={filters.type}
        onChange={(event) => {
          onChange({ ...filters, type: event.target.value });
        }}
      >
        <option value="">{t("practice.any")}</option>
        {QUESTION_TYPES.map((value) => (
          <option key={value} value={value}>
            {t(`practice.type.${value}`)}
          </option>
        ))}
      </SelectField>
      <SelectField
        label={t("practice.filterTopic")}
        value={filters.topic}
        onChange={(event) => {
          onChange({ ...filters, topic: event.target.value });
        }}
      >
        <option value="">{t("practice.any")}</option>
        {TOPICS.map((value) => (
          <option key={value} value={value}>
            {t(`practice.topic.${value}`)}
          </option>
        ))}
      </SelectField>
      <SelectField
        label={t("practice.filterSource")}
        value={filters.source}
        onChange={(event) => {
          onChange({ ...filters, source: event.target.value });
        }}
      >
        <option value="">{t("practice.any")}</option>
        {SOURCES.map((value) => (
          <option key={value} value={value}>
            {t(`practice.source.${value}`)}
          </option>
        ))}
      </SelectField>
      <SelectField
        label={t("practice.filterDone")}
        value={filters.done}
        onChange={(event) => {
          onChange({
            ...filters,
            done: DONE_VALUES.find((value) => value === event.target.value) ?? "all",
          });
        }}
      >
        {DONE_VALUES.map((value) => (
          <option key={value} value={value}>
            {t(`practice.done.${value}`)}
          </option>
        ))}
      </SelectField>
      <SelectField
        label={t("practice.filterPart")}
        value={filters.part === null ? "" : String(filters.part)}
        onChange={(event) => {
          const part = PARTS.find((value) => String(value) === event.target.value);
          onChange({ ...filters, part: part ?? null });
        }}
      >
        <option value="">{t("practice.any")}</option>
        {PARTS.map((value) => (
          <option key={value} value={value}>
            {t("practice.partOption", { part: value })}
          </option>
        ))}
      </SelectField>
    </div>
  );
}
