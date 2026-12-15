import { Button, ErrorState } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { sentenceToolPath } from "../routes";

export type MicProblem = "denied" | "no_device" | "busy" | "unsupported" | "insecure";

export type BrowserFamily = "chrome" | "safari" | "firefox" | "other";

export function browserFamily(userAgent: string): BrowserFamily {
  if (/firefox|fxios/i.test(userAgent)) {
    return "firefox";
  }
  if (/edg|chrome|chromium|crios/i.test(userAgent)) {
    return "chrome";
  }
  if (/safari/i.test(userAgent)) {
    return "safari";
  }
  return "other";
}

export interface MicGuideProps {
  problem: MicProblem;
  sectionId: string;
  onRetry: () => void;
}

export function MicGuide({ problem, sectionId, onRetry }: MicGuideProps) {
  const { t } = useTranslation("listening");
  const family = browserFamily(typeof navigator === "undefined" ? "" : navigator.userAgent);
  const steps = [1, 2, 3];
  const canRetry = problem === "denied" || problem === "no_device" || problem === "busy";
  return (
    <ErrorState kind="fixable" title={t(`shadow.mic.${problem}.title`)}>
      <div className="shadow-guide">
        <p>{t(`shadow.mic.${problem}.message`)}</p>
        {problem === "denied" ? (
          <>
            <h3>{t("shadow.mic.stepsTitle")}</h3>
            <ol>
              {steps.map((step) => (
                <li key={step}>{t(`shadow.mic.steps.${family}.${String(step)}`)}</li>
              ))}
            </ol>
          </>
        ) : null}
        {canRetry ? <Button onClick={onRetry}>{t("shadow.mic.retry")}</Button> : null}
        {problem === "unsupported" || problem === "insecure" ? (
          <Link to={sentenceToolPath(sectionId)}>{t("shadow.mic.toTool")}</Link>
        ) : null}
      </div>
    </ErrorState>
  );
}
