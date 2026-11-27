import { useTranslation } from "react-i18next";

import type { ChoiceOption } from "./choice-model";

export function OptionLegend({ options }: { options: ChoiceOption[] }) {
  const { t } = useTranslation("room");
  if (options.length === 0) {
    return null;
  }
  return (
    <dl className="room-legend" aria-label={t("matching.legend")}>
      {options.map((option) => (
        <div key={option.letter} className="room-legend__row">
          <dt>{option.letter}</dt>
          <dd>{option.text}</dd>
        </div>
      ))}
    </dl>
  );
}
