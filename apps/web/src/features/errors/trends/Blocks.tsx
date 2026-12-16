import { useId } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { ErrorStats } from "../../../api/learning";
import { filteredListPath } from "../paths";
import { causeKey, slugKey } from "../pattern-text";
import { BarRows } from "./BarRows";
import type { BarItem } from "./BarRows";
import { DataTable } from "./DataTable";
import { changeOf, dayLabel, percentOf, rateOf } from "./stats-text";

function Block({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <figure className="error-block" aria-labelledby={id}>
      <figcaption>
        <h3 id={id}>{title}</h3>
      </figcaption>
      {children}
    </figure>
  );
}

function NotEnough({ stats }: { stats: ErrorStats }) {
  const { t } = useTranslation("errors");
  return stats.enough_data ? null : (
    <p role="status">
      {t("trends.notEnough", { answered: stats.totals.answered, min: stats.min_answers })}
    </p>
  );
}

function rateText(t: (key: string) => string, rate: number | null, enough: boolean): string {
  const value = rateOf(rate);
  if (!enough) {
    return "";
  }
  return value.kind === "none" ? t("trends.noData") : value.text;
}

export function Overview({ stats }: { stats: ErrorStats }) {
  const { t } = useTranslation("errors");
  const change = changeOf(stats);
  const rate = rateText(t, stats.totals.rate_per_100, stats.enough_data);
  const items: BarItem[] = [
    {
      key: "answered",
      label: t("trends.answered"),
      value: stats.totals.answered,
      text: String(stats.totals.answered),
    },
    {
      key: "wrong",
      label: t("trends.wrong"),
      value: stats.totals.wrong,
      text: String(stats.totals.wrong),
    },
  ];
  const changeText = !stats.enough_data
    ? ""
    : change === null
      ? t("trends.noEarlier")
      : t(`trends.change.${change.direction}`, { amount: change.amount });
  return (
    <Block title={t("trends.block.overview")}>
      <NotEnough stats={stats} />
      <BarRows
        items={items}
        scale={Math.max(stats.totals.answered, 1)}
        label={t("trends.block.overview")}
      />
      {stats.enough_data ? (
        <>
          <p>{t("trends.rate", { rate })}</p>
          <p>
            {t("trends.versusPrevious")}: {changeText}
          </p>
        </>
      ) : null}
      <DataTable
        caption={t("trends.block.overview")}
        columns={[
          t("trends.period"),
          t("trends.answered"),
          t("trends.wrong"),
          t("trends.ratePer100"),
        ]}
        rows={[
          [t("trends.thisPeriod"), String(stats.totals.answered), String(stats.totals.wrong), rate],
          ...(stats.previous === null
            ? []
            : [
                [
                  t("trends.previousPeriod"),
                  String(stats.previous.answered),
                  String(stats.previous.wrong),
                  rateText(t, stats.previous.rate_per_100, stats.enough_data),
                ],
              ]),
        ]}
      />
    </Block>
  );
}

interface RateRow {
  key: string;
  label: string;
  answered: number;
  wrong: number;
  rate: number | null;
}

function RateBlock({ title, stats, rows }: { title: string; stats: ErrorStats; rows: RateRow[] }) {
  const { t } = useTranslation("errors");
  const items: BarItem[] = rows.map((row) => {
    const counts = t("trends.counts", { answered: row.answered, wrong: row.wrong });
    const shown = rateOf(row.rate);
    if (row.answered === 0 || shown.kind === "none") {
      return { key: row.key, label: row.label, value: null, text: counts };
    }
    return stats.enough_data
      ? {
          key: row.key,
          label: row.label,
          value: Number(shown.text),
          text: `${shown.text} (${counts})`,
        }
      : { key: row.key, label: row.label, value: null, text: counts };
  });
  return (
    <Block title={title}>
      <NotEnough stats={stats} />
      <BarRows items={items} scale={100} label={title} />
      <DataTable
        caption={title}
        columns={[
          t("trends.name"),
          t("trends.answered"),
          t("trends.wrong"),
          t("trends.ratePer100"),
        ]}
        rows={rows.map((row) => [
          row.label,
          String(row.answered),
          String(row.wrong),
          rateText(t, row.rate, stats.enough_data),
        ])}
      />
    </Block>
  );
}

export function BySkill({ stats }: { stats: ErrorStats }) {
  const { t } = useTranslation("errors");
  return (
    <RateBlock
      title={t("trends.block.skill")}
      stats={stats}
      rows={stats.by_skill.map((row) => ({
        key: row.skill,
        label: t(`skill.${row.skill}`),
        answered: row.answered,
        wrong: row.wrong,
        rate: row.rate_per_100,
      }))}
    />
  );
}

export function ByQuestionType({ stats }: { stats: ErrorStats }) {
  const { t } = useTranslation("errors");
  return (
    <RateBlock
      title={t("trends.block.type")}
      stats={stats}
      rows={stats.by_question_type.map((row) => ({
        key: row.question_type,
        label: t(slugKey(row.question_type)),
        answered: row.answered,
        wrong: row.wrong,
        rate: row.rate_per_100,
      }))}
    />
  );
}

export function ByCause({ stats }: { stats: ErrorStats }) {
  const { t } = useTranslation("errors");
  const top = stats.by_cause.slice(0, 5);
  const biggest = Math.max(1, ...top.map((row) => row.count), stats.other_count);
  const items: BarItem[] = [
    ...top.map((row) => ({
      key: row.cause,
      label: t(causeKey(row.cause)),
      value: row.count,
      text: t("trends.causeCount", { count: row.count, percent: percentOf(row.share) }),
      href: filteredListPath(row.cause),
    })),
    ...(stats.other_count > 0
      ? [
          {
            key: "other",
            label: t("trends.otherCauses"),
            value: stats.other_count,
            text: String(stats.other_count),
          },
        ]
      : []),
  ];
  return (
    <Block title={t("trends.block.cause")}>
      <BarRows items={items} scale={biggest} label={t("trends.block.cause")} />
      <DataTable
        caption={t("trends.block.cause")}
        columns={[t("trends.name"), t("trends.count"), t("trends.share")]}
        rows={[
          ...top.map((row) => [
            t(causeKey(row.cause)),
            String(row.count),
            `${String(percentOf(row.share))}%`,
          ]),
          [t("trends.otherCauses"), String(stats.other_count), ""],
        ]}
      />
    </Block>
  );
}

export function Timeline({ stats }: { stats: ErrorStats }) {
  const { t, i18n } = useTranslation("errors");
  const biggest = Math.max(1, ...stats.timeline.map((day) => day.answered));
  const items: BarItem[] = stats.timeline.map((day) => ({
    key: day.date,
    label: dayLabel(day.date, i18n.language),
    value: day.answered,
    inner: day.wrong,
    text: t("trends.counts", { answered: day.answered, wrong: day.wrong }),
  }));
  return (
    <Block title={t("trends.block.timeline")}>
      <BarRows items={items} scale={biggest} label={t("trends.block.timeline")} />
      <DataTable
        caption={t("trends.block.timeline")}
        columns={[t("trends.day"), t("trends.answered"), t("trends.wrong")]}
        rows={stats.timeline.map((day) => [
          dayLabel(day.date, i18n.language),
          String(day.answered),
          String(day.wrong),
        ])}
      />
    </Block>
  );
}
