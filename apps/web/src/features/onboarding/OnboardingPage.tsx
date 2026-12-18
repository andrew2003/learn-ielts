import { Button, LoadingState, Notice, ProgressBar } from "@learn-ielts/ui";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router";

import { ApiError } from "../../api/errors";
import { useSession } from "../../api/session";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { useProfile } from "../settings/queries";
import { useSaveProfile } from "../settings/use-save-profile";
import { FinalScreen } from "./FinalScreen";
import { markWelcomeShown } from "./flow";
import { StepAccount, StepBands, StepLanguage, StepLevels, StepWeakSkill } from "./steps";
import type { StepApi } from "./steps";
import "./onboarding.css";

const LAST = 5;

function stepOf(raw: string | null): number | "done" {
  if (raw === "done") {
    return "done";
  }
  const parsed = Number(raw);
  return Number.isInteger(parsed) && parsed >= 1 && parsed <= LAST ? parsed : 1;
}

export function OnboardingPage() {
  const { t } = useTranslation("onboarding");
  const [params, setParams] = useSearchParams();
  const online = useOnlineStatus();
  const profile = useProfile();
  const userId = useSession().data?.id ?? null;
  const saveProfile = useSaveProfile();
  const step = stepOf(params.get("step"));
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<unknown>(null);
  const [pending, setPending] = useState<(() => Promise<boolean>) | null>(null);
  const stepSave = useRef<() => Promise<boolean>>(() => Promise.resolve(true));

  useEffect(() => {
    if (userId !== null) {
      markWelcomeShown(userId);
    }
  }, [userId]);

  const go = (to: number | "done") => {
    setFailure(null);
    setPending(null);
    setParams({ step: String(to) }, { replace: false });
  };

  if (profile.isPending) {
    return (
      <Page title={t("title")}>
        <LoadingState label={t("loading")} retryLabel={t("retry")} />
      </Page>
    );
  }
  if (profile.isError) {
    return (
      <Page title={t("title")}>
        <QueryError
          error={profile.error}
          onRetry={() => {
            void profile.refetch();
          }}
        />
        <p>
          <Link to="/" className="ui-button ui-button--secondary">
            {t("toHome")}
          </Link>
        </p>
      </Page>
    );
  }
  const saved = profile.data.data;

  const finishFlow = async () => {
    await saveProfile({ onboarding_done: true });
    go("done");
  };

  const run = async (work: () => Promise<boolean>) => {
    setBusy(true);
    setFailure(null);
    setPending(() => work);
    try {
      if (await work()) {
        setPending(null);
      }
    } catch (error) {
      setFailure(error);
    } finally {
      setBusy(false);
    }
  };

  if (step === "done") {
    return (
      <Page title={t("final.title")}>
        <FinalScreen profile={saved} />
      </Page>
    );
  }

  const stepApi: StepApi = {
    profile: saved,
    register: (save) => {
      stepSave.current = save;
    },
    busy,
  };
  return (
    <Page title={t(`steps.${String(step)}.title`)}>
      <div className="onboarding-stack">
        <ProgressBar
          label={t("progress", { current: step, total: LAST })}
          value={step}
          max={LAST}
        />
        <p className="onboarding-muted">{t("progress", { current: step, total: LAST })}</p>
        {online ? null : <Notice kind="warning">{t("offline")}</Notice>}
        {step === 1 ? <StepAccount {...stepApi} /> : null}
        {step === 2 ? <StepBands {...stepApi} /> : null}
        {step === 3 ? <StepWeakSkill {...stepApi} /> : null}
        {step === 4 ? <StepLanguage {...stepApi} /> : null}
        {step === 5 ? <StepLevels {...stepApi} /> : null}
        {failure === null ? null : (
          <Notice kind="error">
            {failure instanceof ApiError && failure.status === 412
              ? t("conflict")
              : t("saveFailed")}
          </Notice>
        )}
        {pending !== null && failure !== null ? (
          <Button
            variant="secondary"
            onClick={() => {
              void run(pending);
            }}
          >
            {t("tryAgain")}
          </Button>
        ) : null}
        <div className="onboarding-nav">
          {step > 1 ? (
            <Button
              variant="secondary"
              onClick={() => {
                go(step - 1);
              }}
            >
              {t("back")}
            </Button>
          ) : null}
          <Button
            variant="secondary"
            disabled={busy}
            onClick={() => {
              if (step === LAST) {
                void run(async () => {
                  await finishFlow();
                  return true;
                });
              } else {
                go(step + 1);
              }
            }}
          >
            {t("skip")}
          </Button>
          <Button
            loading={busy}
            onClick={() => {
              void run(async () => {
                const ok = await stepSave.current();
                if (!ok) {
                  return false;
                }
                if (step === LAST) {
                  await finishFlow();
                } else {
                  go(step + 1);
                }
                return true;
              });
            }}
          >
            {step === LAST ? t("finish") : t("next")}
          </Button>
        </div>
        <p>
          <Button
            variant="secondary"
            disabled={busy}
            onClick={() => {
              void run(async () => {
                await finishFlow();
                return true;
              });
            }}
          >
            {t("skipAll")}
          </Button>
        </p>
      </div>
    </Page>
  );
}
