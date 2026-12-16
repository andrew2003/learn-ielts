import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { widthOf } from "./stats-text";

export interface BarItem {
  key: string;
  label: string;
  /** Bar length in the units of `scale`; `null` draws no bar. */
  value: number | null;
  /** A second, darker part inside the bar. */
  inner?: number;
  text: string;
  href?: string;
}

export interface BarRowsProps {
  items: readonly BarItem[];
  scale: number;
  label: string;
}

/** Bars with their numbers written next to them, so colour is never the only carrier. */
export function BarRows({ items, scale, label }: BarRowsProps) {
  const { t } = useTranslation("errors");
  return (
    <ul className="error-bars" aria-label={label}>
      {items.map((item) => (
        <li key={item.key} className="error-bar">
          <span>
            {item.href === undefined ? item.label : <Link to={item.href}>{item.label}</Link>}
          </span>
          {item.value === null ? (
            <span>{t("trends.noData")}</span>
          ) : (
            <span className="error-bar__track" aria-hidden="true">
              <span
                className="error-bar__fill"
                style={{ width: `${String(widthOf(item.value, scale))}%` }}
              >
                {item.inner === undefined ? null : (
                  <span
                    className="error-bar__inner"
                    style={{ width: `${String(widthOf(item.inner, item.value))}%` }}
                  />
                )}
              </span>
            </span>
          )}
          <span>{item.text}</span>
        </li>
      ))}
    </ul>
  );
}
