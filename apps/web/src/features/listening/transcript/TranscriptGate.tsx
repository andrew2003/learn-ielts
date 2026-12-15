import { EmptyState, ErrorState, LoadingState } from "@learn-ielts/ui";
import type { UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { ReactNode } from "react";

import type { SectionTranscript } from "../../../api/learning";
import { Page } from "../../../app/Page";
import { QueryError } from "../../../app/QueryError";
import { NotFoundPage } from "../../coming-soon/NotFoundPage";
import { transcriptProblem } from "./use-section-transcript";

export interface TranscriptGateProps {
  title: string;
  transcript: UseQueryResult<SectionTranscript>;
  children: (transcript: SectionTranscript) => ReactNode;
}

/** The loading, not found, no transcript, exam open and error states every transcript page shares. */
export function TranscriptGate({ title, transcript, children }: TranscriptGateProps) {
  const { t } = useTranslation("listening");
  const { refetch } = transcript;
  const retry = () => {
    void refetch();
  };
  if (transcript.isPending) {
    return (
      <Page title={title}>
        <LoadingState label={t("gate.loading")} retryLabel={t("gate.retry")} onRetry={retry} />
      </Page>
    );
  }
  if (transcript.isError) {
    const problem = transcriptProblem(transcript.error);
    if (problem === "NOT_FOUND") {
      return <NotFoundPage />;
    }
    return (
      <Page title={title}>
        {problem === "NO_TRANSCRIPT" ? (
          <EmptyState
            message={t("gate.noTranscript")}
            action={
              <Link to="/library" className="ui-button ui-button--primary">
                {t("gate.toLibrary")}
              </Link>
            }
          />
        ) : problem === "EXAM_IN_PROGRESS" ? (
          <ErrorState kind="fixable" title={t("gate.examInProgress")}>
            <Link to="/library">{t("gate.toExam")}</Link>
          </ErrorState>
        ) : (
          <QueryError error={transcript.error} onRetry={retry} />
        )}
      </Page>
    );
  }
  return <Page title={title}>{children(transcript.data)}</Page>;
}
