import { Badge, Button, EmptyState, Icon, LoadingState } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams } from "react-router";

import { Page } from "../../app/Page";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { AddedWords } from "./AddedWords";
import { ProblemState } from "./ProblemState";
import { useDiagnosisQueue } from "./use-diagnosis-queue";
import "./diagnosis.css";

export function DiagnosisQueuePage() {
  const { t } = useTranslation("diagnosis");
  const { attemptId } = useParams();
  const navigate = useNavigate();
  const queue = useDiagnosisQueue(attemptId ?? "");
  if (attemptId === undefined) {
    return <NotFoundPage />;
  }
  const title = t("queue.title");
  if (queue.isPending) {
    return (
      <Page title={title}>
        <LoadingState
          label={t("loading")}
          retryLabel={t("retry")}
          onRetry={() => {
            void queue.refetch();
          }}
        />
      </Page>
    );
  }
  if (queue.isError) {
    return (
      <Page title={title}>
        <ProblemState
          error={queue.error}
          attemptId={attemptId}
          onRetry={() => {
            void queue.refetch();
          }}
        />
      </Page>
    );
  }
  const items = queue.data.queue;
  const next = items.find((item) => item.state === "pending");
  const resultPath = `/attempts/${attemptId}/result`;
  if (items.length === 0) {
    return (
      <Page title={title}>
        <EmptyState
          message={t("queue.empty")}
          action={<Link to={resultPath}>{t("queue.toResult")}</Link>}
        />
      </Page>
    );
  }
  return (
    <Page title={title}>
      <AddedWords />
      <p>{t("queue.lead")}</p>
      <ol className="diagnosis-queue">
        {items.map((item) => (
          <li key={item.question_id} className="diagnosis-queue__item" value={item.number}>
            <span className="diagnosis-queue__number">
              {t("queue.question", { number: item.number })}
            </span>
            {item.part === undefined || item.part === null ? null : (
              <span>{t("queue.part", { part: item.part })}</span>
            )}
            {item.question_type === undefined || item.question_type === null ? null : (
              <span>{item.question_type}</span>
            )}
            <Badge tone={item.state === "done" ? "success" : "warning"}>
              <Icon name={item.state === "done" ? "success" : "info"} size={14} />{" "}
              {t(`queue.state.${item.state}`)}
            </Badge>
            {item.reasons.map((reason) => (
              <Badge key={reason}>{t(`queue.reason.${reason}`)}</Badge>
            ))}
          </li>
        ))}
      </ol>
      {queue.data.remaining > 0 ? (
        <p>{t("queue.remaining", { count: queue.data.remaining })}</p>
      ) : null}
      {next === undefined ? (
        <>
          <p role="status">{t("queue.finished")}</p>
          <Link to={resultPath}>{t("queue.toResult")}</Link>
        </>
      ) : (
        <Button
          onClick={() => {
            void navigate(`/attempts/${attemptId}/diagnosis/${next.question_id}`);
          }}
        >
          {t("queue.start")}
        </Button>
      )}
    </Page>
  );
}
