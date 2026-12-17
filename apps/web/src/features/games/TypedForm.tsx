import { Button, TextField } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

interface TypedFormProps {
  disabled?: boolean;
  onSubmit: (value: string) => void;
}

export function TypedForm({ disabled, onSubmit }: TypedFormProps) {
  const { t } = useTranslation("games");
  const [value, setValue] = useState("");
  return (
    <form
      className="vocab-row game-typed"
      onSubmit={(event) => {
        event.preventDefault();
        if (value.trim() !== "") {
          onSubmit(value);
        }
      }}
    >
      <TextField
        label={t("typed.answer")}
        value={value}
        disabled={disabled}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        onChange={(event) => {
          setValue(event.target.value);
        }}
      />
      <Button type="submit" disabled={disabled}>
        {t("typed.check")}
      </Button>
    </form>
  );
}
