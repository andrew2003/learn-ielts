import { Button, EmptyState, LoadingState, Notice, SelectField } from "@learn-ielts/ui";
import { useRef } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router";

import type { ErrorPatternSummary } from "../../api/learning";
import { QueryError } from "../../app/QueryError";
import { MAX_COUNT, now, snoozeUntil } from "./prefs";
import type { ErrorBookPrefs } from "./prefs";
import { causeKey, KNOWN_CAUSES, LISTENING_TYPES, SKILLS, typeKey } from "./pattern-text";
import { PatternCard } from "./PatternCard";
import { PatternRow } from "./PatternRow";
import { useAllPatterns, useToFix } from "./use-patterns";
import type { PatternFilters } from "./use-patterns";
import { useErrorBookPrefs } from "./use-prefs";
import { useStatusChange } from "./use-status-change";

interface TabProps {
  offline: boolean;
}

const COUNTS = Array.from({ length: MAX_COUNT }, (_, index) => index + 1);

function problemOf(
  change: ReturnType<typeof useStatusChange>,
  pattern: ErrorPatternSummary,
): "changed" | "retry" | null {
  return change.problem?.id === pattern.id ? change.problem.kind : null;
}

export function ToFixTab({ offline }: TabProps) {
  const { t } = useTranslation("errors");
  const { prefs, update } = useErrorBookPrefs();
  const { query, items, snoozedCount } = useToFix(prefs);
  const heading = useRef<HTMLHeadingElement>(null);
  const change = useStatusChange(() => heading.current?.focus());
  const patch = (next: Partial<ErrorBookPrefs>) => {
    update((current) => ({ ...current, ...next }));
  };
  const select = (
    <SelectField
      label={t("toFix.countLabel")}
      value={String(prefs.count)}
      onChange={(event) => {
        patch({ count: Number(event.target.value) });
      }}
    >
      {COUNTS.map((value) => (
        <option key={value} value={value}>
          {t("toFix.countOption", { count: value })}
        </option>
      ))}
    </SelectField>
  );
  let body: ReactNode;
  if (query.isPending) {
    body = (
      <LoadingState
        label={t("loading")}
        retryLabel={t("retry")}
        onRetry={() => void query.refetch()}
      />
    );
  } else if (query.isError) {
    body = <QueryError error={query.error} onRetry={() => void query.refetch()} />;
  } else if (items.length === 0 && snoozedCount === 0) {
    body = (
      <EmptyState
        message={t("toFix.empty")}
        action={<Link to="/listening/practice">{t("toFix.toPractice")}</Link>}
      />
    );
  } else {
    body = (
      <ul className="error-list" aria-label={t("toFix.list")}>
        {items.map((pattern) => (
          <PatternCard
            key={pattern.id}
            pattern={pattern}
            prefs={prefs}
            offline={offline}
            busy={change.pending.includes(pattern.id)}
            problem={problemOf(change, pattern)}
            onLater={() => {
              patch({ snoozed: { ...prefs.snoozed, [pattern.id]: snoozeUntil(now()) } });
              heading.current?.focus();
            }}
            onKeepCareless={() => {
              patch({ careless: { ...prefs.careless, [pattern.id]: pattern.count_7d } });
              heading.current?.focus();
            }}
            onMarkFixed={() => {
              void change.run(pattern.id, "fixed");
            }}
            onNotYet={() => {
              patch({ notYet: { ...prefs.notYet, [pattern.id]: pattern.last_seen_at } });
              heading.current?.focus();
            }}
          />
        ))}
      </ul>
    );
  }
  return (
    <>
      <h2 ref={heading} tabIndex={-1} className="error-heading">
        {t("toFix.heading")}
      </h2>
      {select}
      {snoozedCount === 0 ? null : (
        <p role="status" className="error-snoozed">
          {t("toFix.snoozed", { count: snoozedCount })}{" "}
          <Button
            variant="secondary"
            onClick={() => {
              patch({ snoozed: {} });
            }}
          >
            {t("toFix.showAgain")}
          </Button>
        </p>
      )}
      {body}
    </>
  );
}

function Filters({
  filters,
  onChange,
  withCode,
}: {
  filters: PatternFilters;
  onChange: (next: PatternFilters) => void;
  withCode: boolean;
}) {
  const { t } = useTranslation("errors");
  return (
    <div className="error-filters">
      <SelectField
        label={t("filter.skill")}
        value={filters.skill}
        onChange={(event) => {
          onChange({ ...filters, skill: event.target.value });
        }}
      >
        <option value="">{t("filter.any")}</option>
        {SKILLS.map((skill) => (
          <option key={skill} value={skill}>
            {t(`skill.${skill}`)}
          </option>
        ))}
      </SelectField>
      <SelectField
        label={t("filter.cause")}
        value={filters.cause}
        onChange={(event) => {
          onChange({ ...filters, cause: event.target.value });
        }}
      >
        <option value="">{t("filter.any")}</option>
        {KNOWN_CAUSES.map((cause) => (
          <option key={cause} value={cause}>
            {t(causeKey(cause))}
          </option>
        ))}
      </SelectField>
      {withCode ? (
        <SelectField
          label={t("filter.code")}
          value={filters.code}
          onChange={(event) => {
            onChange({ ...filters, code: event.target.value });
          }}
        >
          <option value="">{t("filter.any")}</option>
          {LISTENING_TYPES.map((code) => (
            <option key={code} value={code}>
              {t(typeKey(code))}
            </option>
          ))}
        </SelectField>
      ) : null}
    </div>
  );
}

function ListTab({ offline, mode }: TabProps & { mode: "all" | "fixed" }) {
  const { t } = useTranslation("errors");
  const [params, setParams] = useSearchParams();
  const filters: PatternFilters = {
    skill: params.get("skill") ?? "",
    cause: params.get("cause") ?? "",
    code: params.get("code") ?? "",
  };
  const { prefs, update } = useErrorBookPrefs();
  const { query, items, truncated, loadingMore } = useAllPatterns(mode, filters);
  const heading = useRef<HTMLHeadingElement>(null);
  const change = useStatusChange(() => heading.current?.focus());
  const headingText = t(mode === "all" ? "all.heading" : "fixed.heading");
  const title = (
    <h2 ref={heading} tabIndex={-1} className="error-heading">
      {headingText}
    </h2>
  );
  const setFilters = (next: PatternFilters) => {
    const params = new URLSearchParams();
    for (const name of ["skill", "cause", "code"] as const) {
      if (next[name] !== "") {
        params.set(name, next[name]);
      }
    }
    setParams(params, { replace: true });
  };
  const patch = (next: Partial<ErrorBookPrefs>) => {
    update((current) => ({ ...current, ...next }));
  };
  const bar = <Filters filters={filters} onChange={setFilters} withCode={mode === "all"} />;
  if (query.isPending) {
    return (
      <>
        {title}
        {bar}
        <LoadingState
          label={t("loading")}
          retryLabel={t("retry")}
          onRetry={() => void query.refetch()}
        />
      </>
    );
  }
  if (query.isError && items.length === 0) {
    return (
      <>
        {title}
        {bar}
        <QueryError error={query.error} onRetry={() => void query.refetch()} />
      </>
    );
  }
  return (
    <>
      {title}
      {bar}
      {loadingMore ? <p role="status">{t("loadingMore")}</p> : null}
      {items.length === 0 && !loadingMore ? (
        <EmptyState
          message={t(mode === "all" ? "all.empty" : "fixed.empty")}
          action={
            mode === "all" ? (
              <Link to="/listening/practice">{t("toFix.toPractice")}</Link>
            ) : undefined
          }
        />
      ) : (
        <ul className="error-list" aria-label={t(mode === "all" ? "all.list" : "fixed.list")}>
          {items.map((pattern) => (
            <PatternRow
              key={pattern.id}
              pattern={pattern}
              prefs={prefs}
              mode={mode}
              offline={offline}
              busy={change.pending.includes(pattern.id)}
              problem={problemOf(change, pattern)}
              onKeepCareless={() => {
                patch({ careless: { ...prefs.careless, [pattern.id]: pattern.count_7d } });
                heading.current?.focus();
              }}
              onMarkFixed={() => {
                void change.run(pattern.id, "fixed");
              }}
              onNotYet={() => {
                patch({ notYet: { ...prefs.notYet, [pattern.id]: pattern.last_seen_at } });
                heading.current?.focus();
              }}
              onReopen={() => {
                void change.run(pattern.id, "reopen");
              }}
            />
          ))}
        </ul>
      )}
      {query.isError ? (
        <QueryError error={query.error} onRetry={() => void query.refetch()} />
      ) : null}
      {truncated ? <Notice kind="info">{t("truncated")}</Notice> : null}
      {query.hasNextPage &&
      !truncated &&
      !loadingMore &&
      filters.cause === "" &&
      filters.code === "" ? (
        <Button
          variant="secondary"
          loading={query.isFetchingNextPage}
          onClick={() => void query.fetchNextPage()}
        >
          {t("loadMore")}
        </Button>
      ) : null}
    </>
  );
}

export const AllTab = (props: TabProps) => <ListTab {...props} mode="all" />;
export const FixedTab = (props: TabProps) => <ListTab {...props} mode="fixed" />;
