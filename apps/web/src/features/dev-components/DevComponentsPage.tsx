import { measureBarCollision } from "../../app/bar-layout";
import {
  Badge,
  Button,
  CheckboxField,
  ConfirmDialog,
  EmptyState,
  ErrorState,
  ICON_NAMES,
  Icon,
  LoadingState,
  Notice,
  OfflineBanner,
  ProgressBar,
  SegmentedControl,
  SelectField,
  Table,
  TextField,
} from "@learn-ielts/ui";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";

import { Page } from "../../app/Page";
import { FONT_SCALES, THEMES, useSettings } from "../../app/settings";
import type { FontScale, Theme } from "../../app/settings";
import { useToast } from "../../app/toast";
import { LANGUAGES } from "../../i18n/setup";
import type { Language } from "../../i18n/setup";

const TOKEN_NAMES = [
  "color-text",
  "color-text-muted",
  "color-bg",
  "color-surface",
  "color-primary",
  "color-on-primary",
  "color-success",
  "color-danger",
  "color-warning",
  "color-ai",
  "color-border",
  "color-focus",
  "color-skeleton",
] as const;

function isLanguage(value: string | null): value is Language {
  return LANGUAGES.includes(value as Language);
}
function toScale(value: string | null): FontScale | null {
  const found = FONT_SCALES.find((scale) => String(scale) === value);
  return found ?? null;
}
function isTheme(value: string | null): value is Theme {
  return THEMES.includes(value as Theme);
}

export function DevComponentsPage() {
  const { t } = useTranslation("dev-components");
  const settings = useSettings();
  const [params] = useSearchParams();
  const toast = useToast();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [fieldValue, setFieldValue] = useState("");
  const [segment, setSegment] = useState<"one" | "two">("one");

  const { setLanguage, setFontScale, setTheme } = settings;
  // The query parameters are for looking and screenshots: applied to this page, never saved.
  useEffect(() => {
    const lang = params.get("lang");
    const scale = toScale(params.get("scale"));
    const theme = params.get("theme");
    if (isLanguage(lang)) {
      setLanguage(lang, { remember: false });
    }
    if (scale !== null) {
      setFontScale(scale);
    }
    if (isTheme(theme)) {
      setTheme(theme, { remember: false });
    }
  }, [params, setLanguage, setFontScale, setTheme]);

  useEffect(() => {
    const main = document.getElementById("main");
    const measure = () => {
      main?.setAttribute(
        "data-horizontal-overflow",
        String(document.documentElement.scrollWidth > window.innerWidth),
      );
      main?.setAttribute("data-bar-overlap", String(measureBarCollision()));
    };
    measure();
    const timer = setTimeout(measure, 300);
    window.addEventListener("resize", measure);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("resize", measure);
    };
  }, []);

  const themeLabel = (theme: Theme) =>
    t(theme === "light" ? "themeLight" : theme === "dark" ? "themeDark" : "themeSystem");

  return (
    <Page title={t("title")}>
      <section aria-labelledby="dc-controls">
        <h2 id="dc-controls">{t("controls")}</h2>
        <div className="control-panel">
          <label>
            {t("language")}
            <select
              value={settings.language}
              onChange={(event) => {
                if (isLanguage(event.target.value)) {
                  settings.setLanguage(event.target.value);
                }
              }}
            >
              {LANGUAGES.map((code) => (
                <option key={code} value={code}>
                  {t(code)}
                </option>
              ))}
            </select>
          </label>
          <label>
            {t("scale")}
            <select
              value={String(settings.fontScale)}
              onChange={(event) => {
                const scale = toScale(event.target.value);
                if (scale !== null) {
                  settings.setFontScale(scale);
                }
              }}
            >
              {FONT_SCALES.map((scale) => (
                <option key={scale} value={String(scale)}>
                  {`${String(scale)}%`}
                </option>
              ))}
            </select>
          </label>
          <label>
            {t("theme")}
            <select
              value={settings.theme}
              onChange={(event) => {
                if (isTheme(event.target.value)) {
                  settings.setTheme(event.target.value);
                }
              }}
            >
              {THEMES.map((theme) => (
                <option key={theme} value={theme}>
                  {themeLabel(theme)}
                </option>
              ))}
            </select>
          </label>
        </div>
      </section>

      <section aria-labelledby="dc-tokens">
        <h2 id="dc-tokens">{t("tokens")}</h2>
        <ul className="swatches">
          {TOKEN_NAMES.map((name) => (
            <li key={name} className="swatch">
              <span className="swatch__chip" style={{ background: `var(--${name})` }} />
              <code>{name}</code>
            </li>
          ))}
        </ul>
      </section>

      <section aria-labelledby="dc-buttons">
        <h2 id="dc-buttons">{t("buttons")}</h2>
        <div className="button-row">
          <Button>{t("buttonPrimary")}</Button>
          <Button variant="secondary">{t("buttonSecondary")}</Button>
          <Button variant="danger-text">{t("buttonDanger")}</Button>
          <Button disabled>{t("buttonDisabled")}</Button>
          <Button loading>{t("buttonLoading")}</Button>
        </div>
      </section>

      <section aria-labelledby="dc-segmented">
        <h2 id="dc-segmented">{t("segmented")}</h2>
        <SegmentedControl
          name="dc-segment"
          label={t("segmentedLabel")}
          value={segment}
          onChange={setSegment}
          options={[
            { value: "one", label: t("segmentedOne") },
            { value: "two", label: t("segmentedTwo"), icon: "sun" },
          ]}
        />
      </section>

      <section aria-labelledby="dc-fields">
        <h2 id="dc-fields">{t("fields")}</h2>
        <TextField
          label={t("fieldDefault")}
          hint={t("fieldHint")}
          value={fieldValue}
          onChange={(event) => {
            setFieldValue(event.target.value);
          }}
        />
        <TextField label={t("fieldError")} error={t("fieldErrorText")} defaultValue="name@" />
        <TextField label={t("fieldDisabled")} disabled defaultValue="-" />
        <TextField label={t("fieldRequired")} required />
      </section>

      <section aria-labelledby="dc-progress">
        <h2 id="dc-progress">{t("progressSection")}</h2>
        <ProgressBar label={t("progressLabel")} value={60} max={100} />
        <ProgressBar label={t("progressWorking")} />
        <SelectField label={t("selectLabel")} hint={t("selectHint")} defaultValue="1">
          <option value="1">{t("selectOne")}</option>
          <option value="2">{t("selectTwo")}</option>
        </SelectField>
        <SelectField label={t("selectErrorLabel")} error={t("selectErrorText")} defaultValue="1">
          <option value="1">{t("selectOne")}</option>
        </SelectField>
        <CheckboxField label={t("checkboxLabel")} hint={t("checkboxHint")} defaultChecked />
        <CheckboxField label={t("checkboxOff")} />
      </section>

      <section aria-labelledby="dc-notices">
        <h2 id="dc-notices">{t("notices")}</h2>
        <Notice kind="info">{t("noticeInfo")}</Notice>
        <Notice kind="success">{t("noticeSuccess")}</Notice>
        <Notice kind="warning">{t("noticeWarning")}</Notice>
        <Notice kind="error">{t("noticeError")}</Notice>
        <p className="badge-row">
          <Badge tone="ai">{t("badgeAi")}</Badge>
          <Badge tone="warning">{t("badgeSoon")}</Badge>
          <Badge>{t("badgeNeutral")}</Badge>
        </p>
      </section>

      <section aria-labelledby="dc-states">
        <h2 id="dc-states">{t("states")}</h2>
        <LoadingState
          label={t("stateLoading")}
          retryLabel={t("buttonPrimary")}
          skeletonDelayMs={0}
          retryDelayMs={0}
          onRetry={() => undefined}
        />
        <EmptyState message={t("stateEmpty")} action={<Button>{t("stateEmptyAction")}</Button>} />
        <ErrorState kind="fixable" title={t("stateFixable")} message={t("stateFixableMessage")} />
        <ErrorState
          kind="system"
          title={t("stateSystem")}
          traceId="0192f3c0-0000-7000-8000-000000000000"
          traceLabel={t("traceLabel")}
          copyLabel={t("buttonSecondary")}
          copiedLabel={t("buttonPrimary")}
          retryLabel={t("buttonPrimary")}
          onRetry={() => undefined}
        />
        <div className="offline-sample">
          <OfflineBanner>{t("stateOffline")}</OfflineBanner>
        </div>
      </section>

      <section aria-labelledby="dc-dialog">
        <h2 id="dc-dialog">{t("dialog")}</h2>
        <Button
          variant="secondary"
          onClick={() => {
            setDialogOpen(true);
          }}
        >
          {t("dialogOpen")}
        </Button>
        <ConfirmDialog
          open={dialogOpen}
          onOpenChange={setDialogOpen}
          title={t("dialogTitle")}
          description={t("dialogDescription")}
          closeLabel={t("dialogClose")}
          confirmLabel={t("dialogConfirm")}
          cancelLabel={t("dialogCancel")}
          onConfirm={() => {
            setDialogOpen(false);
          }}
        />
      </section>

      <section aria-labelledby="dc-toast">
        <h2 id="dc-toast">{t("toast")}</h2>
        <Button
          variant="secondary"
          onClick={() => {
            toast(t("toastMessage"));
          }}
        >
          {t("toastShow")}
        </Button>
      </section>

      <section aria-labelledby="dc-text">
        <h2 id="dc-text">{t("longText")}</h2>
        <p lang="vi">{t("sampleVi")}</p>
        <p lang="en">{t("sampleEn")}</p>
      </section>

      <section aria-labelledby="dc-table">
        <h2 id="dc-table">{t("table")}</h2>
        <Table
          caption={t("tableCaption")}
          regionLabel={t("tableRegion")}
          columns={[
            { key: "name", header: t("tableColName") },
            { key: "note", header: t("tableColNote") },
            { key: "band", header: t("tableColBand") },
          ]}
          rows={[
            {
              id: "1",
              cells: {
                name: t("tableRowName"),
                note: t("tableRowNote"),
                band: t("tableRowBand"),
              },
            },
          ]}
        />
      </section>

      <section aria-labelledby="dc-icons">
        <h2 id="dc-icons">{t("icons")}</h2>
        <ul className="icon-grid">
          {ICON_NAMES.map((name) => (
            <li key={name}>
              <Icon name={name} /> <code>{name}</code>
            </li>
          ))}
        </ul>
      </section>
    </Page>
  );
}
