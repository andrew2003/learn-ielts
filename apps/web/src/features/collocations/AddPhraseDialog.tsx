import { Button, Dialog, Notice, SelectField, TextField } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import type { SyntheticEvent } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import type { CreateCollocationRequest } from "../../api/collocations";
import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { FieldError } from "../../api/errors";
import { intentKeys } from "../vocab/intent";
import { isLocked, lockVocab, orLocked, vocabKeys } from "../vocab/query";
import { L1_MATCHES, lines, MAX_VARIANT_CHARS, MAX_VARIANTS, PATTERNS, REGISTERS } from "./labels";

type Field =
  "phrase" | "pattern" | "meaning_vi" | "meaning_en" | "example" | "wrong_pairing" | "variants";
const FIELDS: readonly Field[] = [
  "phrase",
  "pattern",
  "meaning_vi",
  "meaning_en",
  "example",
  "wrong_pairing",
  "variants",
];

type Problem = "phrase" | "required" | "notInSentence" | "variants" | "full" | "invalid";
type Problems = Partial<Record<Field, Problem>>;

function fromServer(errors: readonly FieldError[]): Problems {
  const found: Problems = {};
  for (const { field, code } of errors) {
    if (field === "contexts" && code === "TOO_MANY") {
      found.example = "full";
      continue;
    }
    const known = FIELDS.find((name) => field === name || field.startsWith(`${name}[`));
    if (known !== undefined) {
      found[known] =
        code === "PHRASE_NOT_IN_SENTENCE"
          ? "notInSentence"
          : known === "phrase"
            ? "phrase"
            : known === "variants"
              ? "variants"
              : "invalid";
    }
  }
  return found;
}

const EMPTY = {
  phrase: "",
  pattern: "",
  meaning_vi: "",
  meaning_en: "",
  example: "",
  l1_match: "unknown",
  register: "",
  wrong_pairing: "",
  variants: "",
};

function AddPhraseForm({ onDone }: { onDone: () => void }) {
  const { t } = useTranslation("collocations");
  const api = useApi();
  const queries = useQueryClient();
  const navigate = useNavigate();
  const [write] = useState(intentKeys);
  const [values, setValues] = useState(EMPTY);
  const [problems, setProblems] = useState<Problems>({});
  const [failed, setFailed] = useState(false);
  const [saving, setSaving] = useState(false);
  const areaId = useId();

  const bind = (name: keyof typeof EMPTY) => ({
    value: values[name],
    onChange: (event: { target: { value: string } }) => {
      setValues((current) => ({ ...current, [name]: event.target.value }));
    },
  });
  const error = (name: Field) => {
    const problem = problems[name];
    return problem === undefined ? {} : { error: t(`error.${problem}`) };
  };

  const check = (): Problems => {
    const found: Problems = {};
    for (const name of ["phrase", "pattern", "meaning_vi"] as const) {
      if (values[name].trim() === "") {
        found[name] = "required";
      }
    }
    const variants = lines(values.variants);
    if (
      variants.length > MAX_VARIANTS ||
      variants.some((item) => item.length > MAX_VARIANT_CHARS)
    ) {
      found.variants = "variants";
    }
    return found;
  };

  const body = (): CreateCollocationRequest => {
    const optional = (name: "meaning_en" | "example" | "wrong_pairing") => {
      const text = values[name].trim();
      return text === "" ? {} : { [name]: text };
    };
    const register = REGISTERS.find((known) => known === values.register);
    const variants = lines(values.variants);
    return {
      phrase: values.phrase.trim(),
      pattern: PATTERNS.find((known) => known === values.pattern) ?? "verb_noun",
      meaning_vi: values.meaning_vi.trim(),
      ...optional("meaning_en"),
      ...optional("example"),
      ...optional("wrong_pairing"),
      l1_match: L1_MATCHES.find((known) => known === values.l1_match) ?? "unknown",
      ...(register === undefined ? {} : { register }),
      ...(variants.length === 0 ? {} : { variants }),
    };
  };

  const save = async (event: SyntheticEvent) => {
    event.preventDefault();
    const found = check();
    setProblems(found);
    setFailed(false);
    if (Object.keys(found).length > 0 || saving) {
      return;
    }
    setSaving(true);
    const request = body();
    try {
      const result = await orLocked(write(request, (key) => api.createCollocation(request, key)));
      if (isLocked(result)) {
        onDone();
        await lockVocab(queries);
        return;
      }
      const merged = "merged_into" in result;
      const id = merged ? result.merged_into : result.id;
      void queries.invalidateQueries({ queryKey: vocabKeys.all });
      await navigate(`/vocabulary/collocations/${id}`, { state: { merged } });
    } catch (caught) {
      const server = caught instanceof ApiError ? fromServer(caught.errors) : {};
      setProblems(server);
      setFailed(Object.keys(server).length === 0);
    } finally {
      setSaving(false);
    }
  };

  return (
    <form className="vocab-stack" noValidate onSubmit={(event) => void save(event)}>
      {failed ? <Notice kind="error">{t("add.failed")}</Notice> : null}
      <TextField
        label={t("add.phrase")}
        maxLength={100}
        required
        {...bind("phrase")}
        {...error("phrase")}
      />
      <SelectField label={t("add.pattern")} required {...bind("pattern")} {...error("pattern")}>
        <option value="">{t("add.choose")}</option>
        {PATTERNS.map((value) => (
          <option key={value} value={value}>
            {t(`pattern.${value}`)}
          </option>
        ))}
      </SelectField>
      <TextField
        label={t("add.meaningVi")}
        maxLength={500}
        required
        {...bind("meaning_vi")}
        {...error("meaning_vi")}
      />
      <TextField
        label={t("add.meaningEn")}
        maxLength={500}
        {...bind("meaning_en")}
        {...error("meaning_en")}
      />
      <TextField
        label={t("add.example")}
        maxLength={500}
        {...bind("example")}
        {...error("example")}
      />
      <SelectField label={t("add.l1")} {...bind("l1_match")}>
        {L1_MATCHES.map((value) => (
          <option key={value} value={value}>
            {t(`l1.${value}`)}
          </option>
        ))}
      </SelectField>
      <SelectField label={t("add.register")} {...bind("register")}>
        <option value="">{t("add.none")}</option>
        {REGISTERS.map((value) => (
          <option key={value} value={value}>
            {t(`register.${value}`)}
          </option>
        ))}
      </SelectField>
      <TextField
        label={t("add.wrongPairing")}
        maxLength={100}
        {...bind("wrong_pairing")}
        {...error("wrong_pairing")}
      />
      <div className="ui-field">
        <label className="ui-field__label" htmlFor={areaId}>
          {t("add.variants")}
        </label>
        <div id={`${areaId}-hint`} className="ui-field__hint">
          {t("add.variantsHint")}
        </div>
        <textarea
          id={areaId}
          className="vocab-textarea"
          aria-describedby={`${areaId}-hint`}
          aria-invalid={problems.variants === undefined ? undefined : true}
          {...bind("variants")}
        />
        {problems.variants === undefined ? null : (
          <div className="ui-field__error">{t(`error.${problems.variants}`)}</div>
        )}
      </div>
      <div>
        <Button type="submit" loading={saving}>
          {t("add.save")}
        </Button>
      </div>
    </form>
  );
}

export function AddPhraseDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation("collocations");
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("add.title")}
      description={t("add.description")}
      closeLabel={t("close")}
    >
      <AddPhraseForm
        onDone={() => {
          onOpenChange(false);
        }}
      />
    </Dialog>
  );
}
