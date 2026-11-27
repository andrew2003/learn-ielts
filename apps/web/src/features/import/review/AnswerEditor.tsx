import { Button, TextField } from "@learn-ielts/ui";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { MAX_VARIANTS, MAX_VARIANT_LENGTH, checkVariants, cleanVariants } from "./variants";
import type { VariantProblem } from "./variants";

export interface AnswerEditorProps {
  number: number;
  initial: readonly string[];
  onSave: (values: string[]) => void;
  onCancel: () => void;
}

export function AnswerEditor({ number, initial, onSave, onCancel }: AnswerEditorProps) {
  const { t } = useTranslation("import-review");
  const [values, setValues] = useState<string[]>(initial.length === 0 ? [""] : [...initial]);
  const [problem, setProblem] = useState<VariantProblem | null>(null);
  const first = useRef<HTMLInputElement>(null);

  useEffect(() => {
    first.current?.focus();
  }, []);

  const save = () => {
    const found = checkVariants(values);
    setProblem(found);
    if (found === null) {
      onSave(cleanVariants(values));
    }
  };

  const failing = problem !== null && "index" in problem ? problem.index : null;
  return (
    <form
      className="review-editor"
      aria-label={t("editor.title", { n: number })}
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
      onClick={(event) => {
        event.stopPropagation();
      }}
    >
      <p className="review-editor__count" role="status">
        {t("editor.counter", { count: values.length, max: MAX_VARIANTS })}
      </p>
      {values.map((value, index) => (
        <div key={index} className="review-editor__row">
          <TextField
            {...(index === 0 ? { ref: first } : {})}
            label={t("editor.variant", { n: index + 1, question: number })}
            value={value}
            {...(failing === index && problem !== null
              ? {
                  error: t(`editor.problem.${problem.code}`, {
                    n: index + 1,
                    max: MAX_VARIANT_LENGTH,
                  }),
                }
              : {})}
            onChange={(event) => {
              const next = [...values];
              next[index] = event.target.value;
              setValues(next);
            }}
          />
          {values.length > 1 ? (
            <Button
              variant="secondary"
              onClick={() => {
                setValues(values.filter((_, at) => at !== index));
                setProblem(null);
              }}
            >
              {t("editor.remove", { n: index + 1, question: number })}
            </Button>
          ) : null}
        </div>
      ))}
      {problem !== null && !("index" in problem) ? (
        <p className="review-editor__error" role="alert">
          {t(`editor.problem.${problem.code}`, { max: MAX_VARIANTS })}
        </p>
      ) : null}
      <div className="review-editor__actions">
        <Button
          variant="secondary"
          onClick={() => {
            setValues([...values, ""]);
            setProblem(null);
          }}
        >
          {t("editor.add")}
        </Button>
        <Button type="submit">{t("editor.save")}</Button>
        <Button variant="secondary" onClick={onCancel}>
          {t("editor.cancel")}
        </Button>
      </div>
    </form>
  );
}
