import { Button, ErrorState, LoadingState, Notice, TextField } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import type { SyntheticEvent } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Navigate, useSearchParams } from "react-router";

import { useApi } from "../../api/context";
import { errorText } from "../../api/error-text";
import { ApiError, NetworkError } from "../../api/errors";
import { safeNext } from "../../api/safe-next";
import { ME_KEY, useSession } from "../../api/session";
import type { Me } from "../../api/client";
import { uuidv7 } from "../../api/uuid";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { describeDevice } from "./device-info";
import { useSecondsLeft } from "./useCountdown";

export const LOGIN_EMAIL_STORAGE_KEY = "learn-ielts.login-email";
const EMAIL_SHAPE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
const DEFAULT_WAIT_SECONDS = 60;

type Outcome =
  | { kind: "invalid" }
  | { kind: "expired" }
  | { kind: "locked" }
  | { kind: "network"; retry: "send" | "verify" }
  | { kind: "error"; error: unknown };

interface Challenge {
  id: string;
  expiresIn: number;
}

interface KeyedAction {
  signature: string;
  key: string;
}

function keyFor(ref: { current: KeyedAction | null }, signature: string): string {
  if (ref.current?.signature !== signature) {
    ref.current = { signature, key: uuidv7() };
  }
  return ref.current.key;
}

function readStoredEmail(): string {
  try {
    return sessionStorage.getItem(LOGIN_EMAIL_STORAGE_KEY) ?? "";
  } catch {
    return "";
  }
}

function storeEmail(value: string): void {
  try {
    sessionStorage.setItem(LOGIN_EMAIL_STORAGE_KEY, value);
  } catch {
    // Private mode: the email is simply not kept across a reload.
  }
}

export function LoginPage() {
  const { t } = useTranslation("auth");
  const { t: tApp } = useTranslation("app");
  const session = useSession();
  const [params] = useSearchParams();
  const next = safeNext(params.get("next"));

  if (session.isPending) {
    return <LoadingState page label={tApp("states.loading")} retryLabel={tApp("states.retry")} />;
  }
  if (session.isError) {
    return <QueryError error={session.error} page onRetry={() => void session.refetch()} />;
  }
  if (session.data !== null) {
    return <Navigate replace to={next} />;
  }
  return (
    <Page title={t("title")}>
      <SignInForm />
    </Page>
  );
}

function SignInForm() {
  const { t } = useTranslation("auth");
  const { t: tApp } = useTranslation("app");
  const api = useApi();
  const queryClient = useQueryClient();
  const { language } = useSettings();

  const [email, setEmail] = useState(readStoredEmail);
  const [emailInvalid, setEmailInvalid] = useState(false);
  const [code, setCode] = useState("");
  const [codeShort, setCodeShort] = useState(false);
  const [challenge, setChallenge] = useState<Challenge | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [pending, setPending] = useState(false);
  const [resendAt, setResendAt] = useState<number | null>(null);
  const [blockedUntil, setBlockedUntil] = useState<number | null>(null);
  const [announcement, setAnnouncement] = useState("");

  const busy = useRef(false);
  const sendKey = useRef<KeyedAction | null>(null);
  const verifyKey = useRef<KeyedAction | null>(null);
  const emailInput = useRef<HTMLInputElement>(null);
  const codeInput = useRef<HTMLInputElement>(null);
  const focusCode = useRef(false);
  const announcedFor = useRef<number | null>(null);

  const resendLeft = useSecondsLeft(resendAt);
  const blockedLeft = useSecondsLeft(blockedUntil);
  const step = challenge === null ? "email" : "code";
  const dead = outcome?.kind === "expired" || outcome?.kind === "locked";

  useEffect(() => {
    if (resendAt !== null && resendLeft === 0 && announcedFor.current === resendAt) {
      announcedFor.current = null;
      setAnnouncement(t("resendReady"));
    }
  }, [resendAt, resendLeft, t]);

  useEffect(() => {
    if (focusCode.current) {
      focusCode.current = false;
      codeInput.current?.focus();
    }
  });

  const updateEmail = (value: string) => {
    setEmail(value);
    storeEmail(value);
    setEmailInvalid(false);
  };

  const send = async () => {
    if (busy.current) {
      return;
    }
    const address = email.trim();
    if (!EMAIL_SHAPE.test(address)) {
      setEmailInvalid(true);
      emailInput.current?.focus();
      return;
    }
    busy.current = true;
    setPending(true);
    try {
      const result = await api.requestOtp(address, language, keyFor(sendKey, address));
      sendKey.current = null;
      const until = Date.now() + result.resend_after * 1000;
      setChallenge({ id: result.challenge_id, expiresIn: result.expires_in });
      setCode("");
      setCodeShort(false);
      setOutcome(null);
      setResendAt(until);
      announcedFor.current = until;
      setAnnouncement(t("resendStart", { seconds: result.resend_after }));
      focusCode.current = true;
    } catch (error) {
      handleFailure(error, "send");
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const verify = async () => {
    if (busy.current || challenge === null) {
      return;
    }
    if (code.length !== 6) {
      setCodeShort(true);
      codeInput.current?.focus();
      return;
    }
    busy.current = true;
    setPending(true);
    try {
      const result = await api.verifyOtp(
        { challengeId: challenge.id, code, device: describeDevice(navigator.userAgent) },
        keyFor(verifyKey, `${challenge.id}:${code}`),
      );
      verifyKey.current = null;
      queryClient.setQueryData<Me | null>(ME_KEY, result.user);
    } catch (error) {
      handleFailure(error, "verify");
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const handleFailure = (error: unknown, action: "send" | "verify") => {
    if (error instanceof NetworkError) {
      setOutcome({ kind: "network", retry: action });
      return;
    }
    if (action === "send") {
      sendKey.current = null;
    } else {
      verifyKey.current = null;
    }
    if (error instanceof ApiError) {
      if (error.code === "OTP_RATE_LIMITED") {
        setBlockedUntil(Date.now() + (error.retryAfterSeconds ?? DEFAULT_WAIT_SECONDS) * 1000);
        setOutcome(null);
        return;
      }
      if (action === "verify") {
        if (error.code === "OTP_EXPIRED") {
          setOutcome({ kind: "expired" });
          return;
        }
        if (error.code === "OTP_LOCKED") {
          setOutcome({ kind: "locked" });
          return;
        }
        if (error.code === "OTP_INVALID" || error.status === 422) {
          setOutcome({ kind: "invalid" });
          focusCode.current = true;
          return;
        }
      } else if (error.status === 422) {
        setEmailInvalid(true);
        return;
      }
    }
    setOutcome({ kind: "error", error });
  };

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    void (step === "email" ? send() : verify());
  };

  const changeEmail = () => {
    setChallenge(null);
    setOutcome(null);
    setCode("");
    setResendAt(null);
    setAnnouncement("");
    announcedFor.current = null;
    verifyKey.current = null;
    setTimeout(() => emailInput.current?.focus(), 0);
  };

  const sendBlocked = blockedLeft > 0;
  const waitLabel = (seconds: number) => t("rateLimited", { seconds });
  const retry = () =>
    void (outcome?.kind === "network" && outcome.retry === "verify" ? verify() : send());

  return (
    <form className="login-form" onSubmit={submit} noValidate>
      {step === "email" ? (
        <TextField
          ref={emailInput}
          type="email"
          name="email"
          label={t("emailLabel")}
          hint={t("emailHint")}
          autoComplete="email"
          inputMode="email"
          required
          value={email}
          error={emailInvalid ? t("emailInvalid") : undefined}
          onChange={(event) => {
            updateEmail(event.target.value);
          }}
        />
      ) : (
        <>
          <p>
            <Trans
              i18nKey="sentTo"
              ns="auth"
              values={{ email, minutes: Math.max(1, Math.ceil((challenge?.expiresIn ?? 0) / 60)) }}
              components={{ strong: <strong /> }}
            />
          </p>
          <Button variant="secondary" onClick={changeEmail}>
            {t("changeEmail")}
          </Button>
          {dead ? (
            <Notice kind="error">{outcome.kind === "expired" ? t("expired") : t("locked")}</Notice>
          ) : (
            <TextField
              ref={codeInput}
              name="code"
              label={t("codeLabel")}
              hint={t("codeHint")}
              inputMode="numeric"
              autoComplete="one-time-code"
              maxLength={12}
              required
              value={code}
              error={
                outcome?.kind === "invalid"
                  ? errorText(t, new ApiError({ status: 422, code: "OTP_INVALID" }))
                  : codeShort
                    ? t("codeShort")
                    : undefined
              }
              onChange={(event) => {
                setCode(event.target.value.replace(/\D/g, "").slice(0, 6));
                setCodeShort(false);
              }}
            />
          )}
        </>
      )}

      {sendBlocked ? <Notice kind="warning">{waitLabel(blockedLeft)}</Notice> : null}

      {outcome?.kind === "network" ? (
        <ErrorState
          kind="fixable"
          title={tApp("states.networkTitle")}
          message={tApp("states.networkMessage")}
          retryLabel={tApp("states.retry")}
          onRetry={retry}
        />
      ) : null}
      {outcome?.kind === "error" ? <QueryError error={outcome.error} onRetry={retry} /> : null}

      <div className="button-row">
        {step === "email" ? (
          <Button type="submit" loading={pending} disabled={sendBlocked}>
            {t("sendCode")}
          </Button>
        ) : dead ? (
          <Button
            type="button"
            loading={pending}
            disabled={sendBlocked}
            onClick={() => void send()}
          >
            {t("newCode")}
          </Button>
        ) : (
          <>
            <Button type="submit" loading={pending} disabled={code.length !== 6}>
              {t("verify")}
            </Button>
            <Button
              variant="secondary"
              disabled={resendLeft > 0 || sendBlocked}
              onClick={() => void send()}
            >
              {resendLeft > 0 ? t("resendIn", { seconds: resendLeft }) : t("resend")}
            </Button>
          </>
        )}
      </div>
      <div className="ui-visually-hidden" role="status" data-testid="resend-announcement">
        {announcement}
      </div>
    </form>
  );
}
