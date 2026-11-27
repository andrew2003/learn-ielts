import { EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import type { ImportState } from "../../api/content";
import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { AudioMapEditor } from "./AudioMapEditor";
import { StepList } from "./StepList";
import { TestChoice, importKey } from "./TestChoice";

export const POLL_MS = 2000;
const STOPPED = ["preview", "completed", "failed", "rejected"];
const CHOICE_STATES = [
  "tests_detected",
  "tests_selected",
  "recognized",
  "transcribed",
  "aligned",
  "preview",
];
const KINDS = ["test", "book", "speaking_set"];
const SKILLS = ["listening", "reading", "writing", "speaking"];
const STATES = [
  "uploaded",
  "checked",
  "paged",
  "tests_detected",
  "tests_selected",
  "recognized",
  "transcribed",
  "aligned",
  "preview",
  "completed",
  "failed",
  "rejected",
];

function PreviewEntry({ state }: { state: ImportState }) {
  const { t } = useTranslation("import");
  const sections = Object.entries(state.sections);
  const stored = sections.filter(([, section]) => section.state === "stored_original");
  return (
    <section aria-labelledby="import-preview-entry">
      <h2 id="import-preview-entry">{t("preview.title")}</h2>
      {state.sections["listening"] === undefined ? null : (
        <Link to={`/import/${state.id}/preview`} className="ui-button ui-button--primary">
          {t("preview.open")}
        </Link>
      )}
      {stored.map(([skill]) => (
        <p key={skill} className="import-reason">
          {t("preview.stored", {
            skill: t(`preview.skill.${SKILLS.includes(skill) ? skill : "other"}`),
          })}
        </p>
      ))}
    </section>
  );
}

export function ImportDetailPage() {
  const { t } = useTranslation("import");
  const { importId = "" } = useParams();
  const api = useApi();
  const queryClient = useQueryClient();
  const online = useOnlineStatus();
  const keys = useRef(new Map<string, string>());
  const [retrying, setRetrying] = useState<string | null>(null);

  const state = useQuery({
    queryKey: importKey(importId),
    queryFn: () => api.getImport(importId),
    refetchInterval: (query) => {
      const data = query.state.data;
      if (data === undefined || STOPPED.includes(data.state)) {
        return false;
      }
      const asking =
        data.kind === "book" && data.state === "tests_detected" && data.selected_tests.length === 0;
      if (asking || document.hidden || !navigator.onLine) {
        return false;
      }
      return POLL_MS;
    },
  });

  const { refetch } = state;
  const settled = state.data !== undefined && STOPPED.includes(state.data.state);
  useEffect(() => {
    if (settled) {
      return undefined;
    }
    const wake = () => {
      if (!document.hidden && navigator.onLine) {
        void refetch();
      }
    };
    document.addEventListener("visibilitychange", wake);
    window.addEventListener("online", wake);
    return () => {
      document.removeEventListener("visibilitychange", wake);
      window.removeEventListener("online", wake);
    };
  }, [settled, refetch]);

  const retry = useMutation({
    mutationFn: async (step: string) => {
      const id = keys.current.get(step) ?? uuidv7();
      keys.current.set(step, id);
      try {
        return await api.retryImport(importId, step, id);
      } catch (error) {
        if (error instanceof ApiError && error.code === "STEP_NOT_FAILED") {
          return null;
        }
        throw error;
      }
    },
    onMutate: (step) => {
      setRetrying(step);
    },
    onSuccess: (next, step) => {
      keys.current.delete(step);
      if (next === null) {
        void state.refetch();
      } else {
        queryClient.setQueryData(importKey(importId), next);
      }
    },
    onSettled: () => {
      setRetrying(null);
    },
  });

  if (state.isPending) {
    return (
      <LoadingState
        page
        label={t("states.loading", { ns: "app" })}
        retryLabel={t("states.retry", { ns: "app" })}
      />
    );
  }
  if (state.isError) {
    if (state.error instanceof ApiError && state.error.status === 404) {
      return <NotFoundPage />;
    }
    return (
      <QueryError
        page
        error={state.error}
        onRetry={() => {
          void state.refetch();
        }}
      />
    );
  }
  const data = state.data;
  const failed = data.state === "failed" || data.state === "rejected";
  const showChoice =
    data.kind === "book" && (data.selected_tests.length > 0 || CHOICE_STATES.includes(data.state));
  return (
    <Page title={t("detail.title")}>
      {online ? null : <p className="import-reason">{t("detail.offline")}</p>}
      <p>
        {t("detail.kind", {
          kind: t(`drafts.kind.${KINDS.includes(data.kind) ? data.kind : "other"}`),
        })}
        {" · "}
        {t("detail.state", {
          state: t(`drafts.state.${STATES.includes(data.state) ? data.state : "other"}`),
        })}
      </p>
      {failed ? (
        <Notice kind="error">
          <p role="alert">{t(data.state === "failed" ? "detail.failed" : "detail.rejected")}</p>
          <Link to="/import">{t("detail.backToImport")}</Link>
        </Notice>
      ) : null}
      {data.steps.length === 0 ? (
        <EmptyState message={t("detail.noSteps")} />
      ) : (
        <StepList
          steps={data.steps}
          retrying={retrying}
          onRetry={(step) => {
            retry.mutate(step);
          }}
        />
      )}
      {retry.isError ? (
        <QueryError
          error={retry.error}
          onRetry={() => {
            retry.mutate(retry.variables);
          }}
        />
      ) : null}
      {showChoice ? <TestChoice state={data} /> : null}
      {data.state === "preview" ? <PreviewEntry state={data} /> : null}
      <AudioMapEditor state={data} />
    </Page>
  );
}
