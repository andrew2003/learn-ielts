import { Badge, Button, ConfirmDialog, EmptyState, LoadingState, Notice } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useNavigate, useParams } from "react-router";

import type { Collocation } from "../../api/collocations";
import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { ExamLocked } from "../vocab/ExamLocked";
import { intentKeys } from "../vocab/intent";
import { isLocked, lockVocab, orLocked, vocabKeys } from "../vocab/query";
import { meaningOf } from "../vocab/text";
import { useFlushOnOpen, useOutbox } from "../vocab/use-outbox";
import { usePolled } from "../vocab/use-polled";
import { CollocationFields, collocationKey, StateField } from "./CollocationFields";
import { stepKey } from "./labels";
import { SentenceCheck } from "./SentenceCheck";
import "../vocab/vocab.css";

const LIST = "/vocabulary/collocations";

interface CardViewProps {
  item: Collocation;
  onLocked: () => void;
  check: { gaveUp: boolean; again: () => void };
}

function CardView({ item, onLocked, check }: CardViewProps) {
  const { t } = useTranslation("collocations");
  const { language } = useSettings();
  const api = useApi();
  const queries = useQueryClient();
  const navigate = useNavigate();
  const merged = (useLocation().state as { merged?: boolean } | null)?.merged === true;
  const [write] = useState(intentKeys);
  const [problem, setProblem] = useState<"editedElsewhere" | "deleteFailed" | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const key = collocationKey(item.id);

  const store = (next: Collocation) => {
    queries.setQueryData(key, next);
  };

  const remove = async () => {
    setDeleting(true);
    setProblem(null);
    try {
      await write(["delete", item.id, item.revision], (id) =>
        api.deleteCollocation(item.id, item.revision, id),
      );
      void queries.invalidateQueries({ queryKey: vocabKeys.collocations });
      await navigate(LIST, { state: { deleted: { id: item.id, phrase: item.phrase } } });
    } catch (error) {
      if (error instanceof ApiError && error.code === "DELETED_BUT_EDITED") {
        await queries.refetchQueries({ queryKey: key });
        setProblem("editedElsewhere");
      } else {
        setProblem("deleteFailed");
      }
    } finally {
      setDeleting(false);
      setConfirming(false);
    }
  };

  return (
    <Page title={item.phrase}>
      <div className="vocab-stack">
        {merged ? <Notice kind="success">{t("card.merged")}</Notice> : null}
        <p className="vocab-row">
          <em>{t(`pattern.${item.pattern}`)}</em>
          <span>{meaningOf(item.meaning, language)?.text ?? t("noMeaning")}</span>
          {item.l1_match === "different" ? <Badge tone="warning">{t("different")}</Badge> : null}
        </p>
        <p className="vocab-muted">{t("card.step", { step: t(stepKey(item.step)) })}</p>
        {problem === null ? null : <Notice kind="error">{t(`card.${problem}`)}</Notice>}
        {item.sentence_check === undefined ? null : (
          <SentenceCheck
            check={item.sentence_check}
            gaveUp={check.gaveUp}
            onCheckAgain={check.again}
          />
        )}
        <h2>{t("card.sentences")}</h2>
        {item.contexts.length === 0 ? (
          <p>{t("card.noSentences")}</p>
        ) : (
          <ul className="vocab-list">
            {item.contexts.map((context) => (
              <li key={context.id} className="vocab-card">
                <p>{context.sentence}</p>
              </li>
            ))}
          </ul>
        )}
        <h2>{t("card.fields")}</h2>
        <CollocationFields item={item} onSaved={store} onLocked={onLocked} />
        <StateField item={item} onSaved={store} onLocked={onLocked} />
        <div className="vocab-row">
          <Button
            variant="danger-text"
            onClick={() => {
              setConfirming(true);
            }}
          >
            {t("card.delete")}
          </Button>
          <Link className="vocab-tap" to={LIST}>
            {t("back")}
          </Link>
        </div>
        <ConfirmDialog
          open={confirming}
          onOpenChange={setConfirming}
          title={t("card.deleteTitle")}
          description={t("card.deleteText")}
          closeLabel={t("close")}
          cancelLabel={t("cancel")}
          confirmLabel={t("card.deleteConfirm")}
          onConfirm={() => void remove()}
          busy={deleting}
          danger
        />
      </div>
    </Page>
  );
}

export function CollocationPage() {
  const { t } = useTranslation("collocations");
  const { collocationId = "" } = useParams();
  const api = useApi();
  const queries = useQueryClient();
  const outbox = useOutbox();
  useFlushOnOpen(outbox.flush);
  const { query, gaveUp } = usePolled({
    queryKey: collocationKey(collocationId),
    queryFn: () => orLocked(api.getCollocation(collocationId)),
    pending: (data) => !isLocked(data) && data.sentence_check?.state === "pending",
  });
  const retry = () => void query.refetch();
  if (query.data !== undefined && !isLocked(query.data)) {
    return (
      <CardView
        key={collocationId}
        item={query.data}
        onLocked={() => void lockVocab(queries)}
        check={{ gaveUp, again: retry }}
      />
    );
  }
  const body = () => {
    if (query.data !== undefined) {
      return <ExamLocked />;
    }
    if (query.error instanceof ApiError && query.error.status === 404) {
      return (
        <EmptyState
          message={t("card.notFound")}
          action={
            <Link className="vocab-tap" to={LIST}>
              {t("back")}
            </Link>
          }
        />
      );
    }
    return query.isError ? (
      <QueryError error={query.error} onRetry={retry} />
    ) : (
      <LoadingState label={t("loading")} retryLabel={t("retry")} onRetry={retry} />
    );
  };
  return <Page title={t("title")}>{body()}</Page>;
}
