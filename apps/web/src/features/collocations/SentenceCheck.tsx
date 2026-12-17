import { Badge, Button } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { SentenceCheckData } from "../../api/collocations";
import { useApi } from "../../api/context";
import { useSettings } from "../../app/settings";
import { isLocked, orLocked, vocabKeys } from "../vocab/query";
import { meaningOf } from "../vocab/text";
import { usePolled } from "../vocab/use-polled";

interface SentenceCheckProps {
  check: SentenceCheckData;
  gaveUp: boolean;
  onCheckAgain: () => void;
}

/** What the AI said about a sentence the learner wrote. An opinion, never a grade. */
export function SentenceCheck({ check, gaveUp, onCheckAgain }: SentenceCheckProps) {
  const { t } = useTranslation("collocations");
  const { language } = useSettings();
  const comment = check.comment === undefined ? null : meaningOf(check.comment, language);
  return (
    <section className="vocab-card" aria-label={t("check.title")}>
      <p className="vocab-row">
        <strong>{t("check.title")}</strong>
        <Badge tone="ai">{t("ai")}</Badge>
        <span className="vocab-muted">{t("check.opinion")}</span>
      </p>
      <p>{check.sentence}</p>
      {check.state === "pending" && !gaveUp ? <p role="status">{t("check.pending")}</p> : null}
      {check.state === "pending" && gaveUp ? (
        <div>
          <Button variant="secondary" onClick={onCheckAgain}>
            {t("checkAgain")}
          </Button>
        </div>
      ) : null}
      {check.state === "failed" ? <p role="status">{t("check.failed")}</p> : null}
      {check.state !== "ready" ? null : (
        <div role="status">
          {check.verdict === undefined ? null : <p>{t(`check.verdict.${check.verdict}`)}</p>}
          {comment === null ? null : <p>{comment.text}</p>}
          {check.suggestion === undefined ? null : (
            <p>{t("check.suggestion", { text: check.suggestion })}</p>
          )}
        </div>
      )}
    </section>
  );
}

const plain = (text: string): string => text.normalize("NFC").trim().replace(/\s+/gu, " ");

/** The check of the sentence just written; a check of another sentence is not shown. */
export function StudyCheck({
  collocationId,
  sentence,
}: {
  collocationId: string;
  sentence: string;
}) {
  const api = useApi();
  const { query, gaveUp } = usePolled({
    queryKey: [...vocabKeys.all, "check", collocationId, sentence],
    queryFn: () => orLocked(api.getCollocation(collocationId)),
    pending: (data) => !isLocked(data) && data.sentence_check?.state === "pending",
  });
  const data = query.data;
  const check = data === undefined || isLocked(data) ? undefined : data.sentence_check;
  return check === undefined || plain(check.sentence) !== plain(sentence) ? null : (
    <SentenceCheck check={check} gaveUp={gaveUp} onCheckAgain={() => void query.refetch()} />
  );
}
