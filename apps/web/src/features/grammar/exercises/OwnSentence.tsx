import { Button } from "@learn-ielts/ui";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { TEXT_LIMIT } from "./kinds";
import type { KindProps } from "./kinds";

export function OwnSentence({ exercise, locked, previous, submit }: KindProps) {
  const { t } = useTranslation("grammar");
  const id = useId();
  const [value, setValue] = useState(typeof previous === "string" ? previous : "");
  return (
    <form
      className="grammar-stack"
      onSubmit={(event) => {
        event.preventDefault();
        if (!locked && value.trim() !== "") {
          submit(value.trim());
        }
      }}
    >
      {exercise.text === null ? null : <p className="grammar-sentence">{exercise.text}</p>}
      <label htmlFor={id} className="ui-field__label">
        {t("exercise.ownLabel")}
      </label>
      <textarea
        id={id}
        className="grammar-textarea"
        maxLength={TEXT_LIMIT}
        autoComplete="off"
        spellCheck={false}
        autoCapitalize="off"
        value={value}
        disabled={locked}
        onChange={(event) => {
          setValue(event.target.value);
        }}
      />
      <p className="grammar-muted">
        {t("exercise.counter", { count: value.length, max: TEXT_LIMIT })}
      </p>
      <Button type="submit" disabled={locked || value.trim() === ""}>
        {t("exercise.checkOwn")}
      </Button>
    </form>
  );
}
