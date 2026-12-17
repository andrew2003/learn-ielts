import { Dialog, Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { CardContextInput } from "../../api/vocabulary";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { AddWordForm } from "./AddWordForm";
import "./vocab.css";

export interface LookupRequest {
  /** Empty lets the learner type the word. */
  word: string;
  context?: CardContextInput | undefined;
}

export function LookupDialog({
  request,
  onClose,
}: {
  request: LookupRequest | null;
  onClose: () => void;
}) {
  const { t } = useTranslation("vocab");
  const online = useOnlineStatus();
  return (
    <Dialog
      open={request !== null}
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
      title={t("lookup.title")}
      description={t("lookup.description")}
      closeLabel={t("close")}
    >
      {request === null ? null : (
        <div className="vocab-stack">
          {online ? null : <Notice kind="warning">{t("lookup.offline")}</Notice>}
          <AddWordForm initialWord={request.word} context={request.context} onLeave={onClose} />
        </div>
      )}
    </Dialog>
  );
}
