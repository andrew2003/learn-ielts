import { Button, EmptyState, LoadingState, SegmentedControl } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";

import { QueryError } from "../../../app/QueryError";
import { ByCause, ByQuestionType, BySkill, Overview, Timeline } from "./Blocks";
import { csvFileName, downloadCsv, toCsv } from "./csv";
import { isMode, isRange, MODES, RANGES } from "./stats-text";
import { useStats } from "./use-stats";

export function TrendsTab() {
  const { t } = useTranslation("errors");
  const [params, setParams] = useSearchParams();
  const rangeParam = params.get("range");
  const modeParam = params.get("mode");
  const range = isRange(rangeParam) ? rangeParam : "30d";
  const mode = isMode(modeParam) ? modeParam : "all";
  const query = useStats(range, mode);
  const choose = (name: "range" | "mode", value: string) => {
    const next = new URLSearchParams(params);
    next.set(name, value);
    setParams(next, { replace: true });
  };
  const stats = query.data;
  return (
    <div className="error-trends">
      <h2 className="error-heading">{t("trends.heading")}</h2>
      <div className="error-actions error-no-print">
        <SegmentedControl
          label={t("trends.range")}
          name="error-range"
          value={range}
          options={RANGES.map((value) => ({ value, label: t(`trends.rangeOption.${value}`) }))}
          onChange={(value) => {
            choose("range", value);
          }}
        />
        <SegmentedControl
          label={t("trends.mode")}
          name="error-mode"
          value={mode}
          options={MODES.map((value) => ({ value, label: t(`trends.modeOption.${value}`) }))}
          onChange={(value) => {
            choose("mode", value);
          }}
        />
        <Button
          variant="secondary"
          disabled={stats === undefined}
          onClick={() => {
            if (stats !== undefined) {
              downloadCsv(toCsv(stats), csvFileName(range, mode));
            }
          }}
        >
          {t("trends.csv")}
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            window.print();
          }}
        >
          {t("trends.print")}
        </Button>
      </div>
      {query.isPending ? (
        <LoadingState
          label={t("loading")}
          retryLabel={t("retry")}
          onRetry={() => void query.refetch()}
        />
      ) : null}
      {query.isError ? (
        <QueryError error={query.error} onRetry={() => void query.refetch()} />
      ) : null}
      {stats === undefined ? null : stats.totals.answered === 0 && stats.timeline.length === 0 ? (
        <EmptyState message={t("trends.empty")} />
      ) : (
        <>
          <Overview stats={stats} />
          <BySkill stats={stats} />
          <ByCause stats={stats} />
          <ByQuestionType stats={stats} />
          <Timeline stats={stats} />
        </>
      )}
    </div>
  );
}
