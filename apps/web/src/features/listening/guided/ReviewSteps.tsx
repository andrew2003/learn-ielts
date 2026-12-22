import { Button } from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../../api/context";
import type { GuidedSession } from "../../../api/daily";
import { dictationPath, sentenceToolPath } from "../routes";

interface Props {
  session: GuidedSession;
  disabled: boolean;
  onNext: () => void;
}

export function DiagnoseStep({ session, disabled, onNext }: Props) {
  const { t } = useTranslation("guided");
  return (
    <>
      <p>{t("diagnose.lead")}</p>
      {session.attempt_id === null ? null : (
        <p>
          <Link
            to={`/attempts/${session.attempt_id}/diagnosis`}
            className="ui-button ui-button--secondary"
          >
            {t("diagnose.open")}
          </Link>
        </p>
      )}
      <Button disabled={disabled} onClick={onNext}>
        {t("next")}
      </Button>
    </>
  );
}

export function FixStep({ session, disabled, onNext }: Props) {
  const { t } = useTranslation("guided");
  return (
    <>
      <p>{t("fix.lead")}</p>
      <p className="guided-row">
        <Link to={dictationPath(session.section_id)} className="ui-button ui-button--secondary">
          {t("fix.dictation")}
        </Link>
        <Link to={sentenceToolPath(session.section_id)} className="ui-button ui-button--secondary">
          {t("fix.sentences")}
        </Link>
      </p>
      <Button disabled={disabled} onClick={onNext}>
        {t("next")}
      </Button>
    </>
  );
}

export function WrapUp({ session, disabled, onNext }: Props) {
  const { t } = useTranslation("guided");
  const api = useApi();
  const level = useQuery({
    queryKey: ["listening-level"],
    queryFn: () => api.getListeningLevel(),
  });
  const openPart = level.data?.open_part ?? 0;
  return (
    <>
      {session.result === null ? null : <p>{t("result", session.result)}</p>}
      <p>{session.previous === null ? t("wrap.first") : t("wrap.previous", session.previous)}</p>
      {openPart > session.part ? <p>{t("wrap.partOpen", { part: openPart })}</p> : null}
      <Button disabled={disabled} onClick={onNext}>
        {t("wrap.finish")}
      </Button>
    </>
  );
}
