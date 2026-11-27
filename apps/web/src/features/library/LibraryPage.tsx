import { Button, EmptyState, LoadingState, SelectField, TextField } from "@learn-ielts/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router";

import { useApi } from "../../api/context";
import type { Skill, TestSetSummary } from "../../api/content";
import { useSession } from "../../api/session";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { formatDate } from "../import/format";
import { TestRow, useBadgeTexts } from "./TestRow";

const SKILLS: readonly Skill[] = ["listening", "reading", "writing", "speaking"];
export const SEARCH_DEBOUNCE_MS = 300;

function skillFrom(value: string | null): Skill | undefined {
  return SKILLS.find((skill) => skill === value);
}

function TestSets() {
  const { t } = useTranslation("library");
  const api = useApi();
  const { language } = useSettings();
  const me = useSession().data;
  const text = useBadgeTexts();
  const sets = useInfiniteQuery({
    queryKey: ["test-sets"],
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) => api.listTestSets(pageParam),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
  });
  const items: TestSetSummary[] = sets.data?.pages.flatMap((page) => page.items) ?? [];
  return (
    <section aria-labelledby="library-sets">
      <h2 id="library-sets">{t("sets.title")}</h2>
      {sets.isPending ? (
        <LoadingState
          label={t("states.loading", { ns: "app" })}
          retryLabel={t("states.retry", { ns: "app" })}
        />
      ) : null}
      {sets.isError && items.length === 0 ? (
        <QueryError
          error={sets.error}
          onRetry={() => {
            void sets.refetch();
          }}
        />
      ) : null}
      {sets.isSuccess && items.length === 0 ? <EmptyState message={t("sets.empty")} /> : null}
      {items.length > 0 ? (
        <ul className="library-sets" aria-label={t("sets.list")}>
          {items.map((set) => (
            <li key={set.id} className="library-card">
              <Link to={`/library/sets/${set.id}`} className="library-row__title">
                {set.title}
              </Link>
              <p className="library-card__meta">
                {t("sets.count", { count: set.test_count })} · {text.source(set.source)} ·{" "}
                {formatDate(set.created_at, language, me?.tz)}
              </p>
            </li>
          ))}
        </ul>
      ) : null}
      {sets.hasNextPage ? (
        <Button
          variant="secondary"
          loading={sets.isFetchingNextPage}
          onClick={() => {
            void sets.fetchNextPage();
          }}
        >
          {t("loadMore")}
        </Button>
      ) : null}
    </section>
  );
}

export function LibraryPage() {
  const { t } = useTranslation("library");
  const api = useApi();
  const [params, setParams] = useSearchParams();
  const skill = skillFrom(params.get("skill"));
  const q = params.get("q") ?? "";
  const [typed, setTyped] = useState(q);
  const [applied, setApplied] = useState(q);

  useEffect(() => {
    setTyped(q);
    setApplied(q);
  }, [q]);

  useEffect(() => {
    if (typed === applied) {
      return;
    }
    const timer = window.setTimeout(() => {
      setApplied(typed);
      setParams(
        (old) => {
          const next = new URLSearchParams(old);
          if (typed === "") {
            next.delete("q");
          } else {
            next.set("q", typed);
          }
          return next;
        },
        { replace: true },
      );
    }, SEARCH_DEBOUNCE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [typed, applied, setParams]);

  const tests = useInfiniteQuery({
    queryKey: ["tests", skill ?? "", applied],
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) =>
      api.listTests({ ...(skill === undefined ? {} : { skill }), q: applied }, pageParam),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
  });
  const items = tests.data?.pages.flatMap((page) => page.items) ?? [];
  const filtered = skill !== undefined || applied !== "";

  const clear = () => {
    setTyped("");
    setApplied("");
    setParams({}, { replace: true });
  };

  return (
    <Page title={t("title")}>
      <p>
        <Link to="/import" className="ui-button ui-button--primary">
          {t("add")}
        </Link>
      </p>
      <TestSets />
      <section aria-labelledby="library-tests">
        <h2 id="library-tests">{t("tests.title")}</h2>
        <div className="library-filters">
          <SelectField
            label={t("filters.skill")}
            value={skill ?? ""}
            onChange={(event) => {
              setParams(
                (old) => {
                  const next = new URLSearchParams(old);
                  if (event.target.value === "") {
                    next.delete("skill");
                  } else {
                    next.set("skill", event.target.value);
                  }
                  return next;
                },
                { replace: true },
              );
            }}
          >
            <option value="">{t("filters.allSkills")}</option>
            {SKILLS.map((value) => (
              <option key={value} value={value}>
                {t(`skill.${value}`)}
              </option>
            ))}
          </SelectField>
          <TextField
            label={t("filters.search")}
            type="search"
            value={typed}
            onChange={(event) => {
              setTyped(event.target.value);
            }}
          />
        </div>
        {tests.isPending ? (
          <LoadingState
            label={t("states.loading", { ns: "app" })}
            retryLabel={t("states.retry", { ns: "app" })}
          />
        ) : null}
        {tests.isError && items.length === 0 ? (
          <QueryError
            error={tests.error}
            onRetry={() => {
              void tests.refetch();
            }}
          />
        ) : null}
        {tests.isSuccess && items.length === 0 ? (
          <EmptyState
            message={filtered ? t("tests.noMatch") : t("tests.empty")}
            action={
              filtered ? (
                <Button onClick={clear}>{t("filters.clear")}</Button>
              ) : (
                <Link to="/import" className="ui-button ui-button--primary">
                  {t("add")}
                </Link>
              )
            }
          />
        ) : null}
        {items.length > 0 ? (
          <ul className="library-list" aria-label={t("tests.list")}>
            {items.map((test) => (
              <TestRow key={test.id} test={test} />
            ))}
          </ul>
        ) : null}
        {tests.isError && items.length > 0 ? (
          <QueryError
            error={tests.error}
            onRetry={() => {
              void tests.fetchNextPage();
            }}
          />
        ) : null}
        {tests.hasNextPage ? (
          <Button
            variant="secondary"
            loading={tests.isFetchingNextPage}
            onClick={() => {
              void tests.fetchNextPage();
            }}
          >
            {t("loadMore")}
          </Button>
        ) : null}
      </section>
    </Page>
  );
}
