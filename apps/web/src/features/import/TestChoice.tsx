import { Badge, Button, CheckboxField, LoadingState, Notice } from "@learn-ielts/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../api/context";
import type { ImportState } from "../../api/content";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import { QueryError } from "../../app/QueryError";

export const MAX_TESTS = 4;
export const importKey = (id: string) => ["import", id] as const;
const SKILLS = ["listening", "reading", "writing", "speaking"];

export function TestChoice({ state }: { state: ImportState }) {
  const { t } = useTranslation("import");
  const api = useApi();
  const queryClient = useQueryClient();
  const [checked, setChecked] = useState<number[]>([]);
  const key = useRef<{ body: string; key: string } | null>(null);
  const detected = useQuery({
    queryKey: ["detected", state.id],
    queryFn: () => api.listDetectedTests(state.id),
    refetchInterval: (query) =>
      query.state.error instanceof ApiError && query.state.error.code === "NOT_READY"
        ? 2000
        : false,
  });
  const choose = useMutation({
    mutationFn: () => {
      const tests = [...checked].sort((a, b) => a - b);
      const body = JSON.stringify(tests);
      if (key.current?.body !== body) {
        key.current = { body, key: uuidv7() };
      }
      return api.selectTests(state.id, tests, key.current.key);
    },
    onSuccess: (next) => {
      key.current = null;
      queryClient.setQueryData(importKey(state.id), next);
    },
  });

  if (state.selected_tests.length > 0) {
    return (
      <section aria-labelledby="import-choice">
        <h2 id="import-choice">{t("choice.title")}</h2>
        <p>
          {t("choice.chosen", {
            tests: state.selected_tests.map((n) => `Test ${String(n)}`).join(", "),
          })}
        </p>
      </section>
    );
  }
  const waiting =
    detected.isError && detected.error instanceof ApiError && detected.error.code === "NOT_READY";
  const full = checked.length >= MAX_TESTS;
  const reason = checked.length === 0 ? t("choice.reasonNone") : null;

  return (
    <section aria-labelledby="import-choice">
      <h2 id="import-choice">{t("choice.title")}</h2>
      {detected.isPending || waiting ? (
        <LoadingState label={t("choice.waiting")} retryLabel={t("states.retry", { ns: "app" })} />
      ) : null}
      {detected.isError && !waiting ? (
        <QueryError
          error={detected.error}
          onRetry={() => {
            void detected.refetch();
          }}
        />
      ) : null}
      {detected.isSuccess ? (
        <>
          <p>{t("choice.lead")}</p>
          <ul className="import-tests" aria-label={t("choice.listLabel")}>
            {detected.data.items.map((test) => {
              const on = checked.includes(test.n);
              const blocked = full && !on;
              return (
                <li key={test.n} className="import-test">
                  <CheckboxField
                    label={t("choice.testName", { n: test.n })}
                    checked={on}
                    disabled={blocked}
                    hint={
                      <>
                        {t("choice.printedPage", { page: test.printed_page })}{" "}
                        {test.skills.map((skill) => (
                          <Badge key={skill} tone="primary">
                            {t(`choice.skill.${SKILLS.includes(skill) ? skill : "other"}`)}
                          </Badge>
                        ))}{" "}
                        <Badge tone={test.audio_matched ? "success" : "warning"}>
                          {test.audio_matched ? t("choice.audioFound") : t("choice.audioMissing")}
                        </Badge>
                        {test.audio_matched ? null : <> {t("choice.noAudioNote")}</>}
                        {blocked ? <> {t("choice.limit", { max: MAX_TESTS })}</> : null}
                      </>
                    }
                    onChange={(event) => {
                      setChecked((old) =>
                        event.target.checked ? [...old, test.n] : old.filter((n) => n !== test.n),
                      );
                    }}
                  />
                </li>
              );
            })}
          </ul>
          <Button
            aria-disabled={reason !== null ? true : undefined}
            aria-describedby={reason !== null ? "import-choice-reason" : undefined}
            loading={choose.isPending}
            onClick={() => {
              if (reason === null) {
                choose.mutate();
              }
            }}
          >
            {t("choice.button")}
          </Button>
          {reason === null ? null : (
            <p id="import-choice-reason" className="import-reason">
              {reason}
            </p>
          )}
          <p>{t("choice.onlyChosen")}</p>
        </>
      ) : null}
      {choose.isError ? (
        choose.error instanceof ApiError && choose.error.status < 500 ? (
          <Notice kind="error">
            <span role="alert">{t("choice.failed")}</span>
          </Notice>
        ) : (
          <QueryError
            error={choose.error}
            onRetry={() => {
              choose.mutate();
            }}
          />
        )
      ) : null}
    </section>
  );
}
