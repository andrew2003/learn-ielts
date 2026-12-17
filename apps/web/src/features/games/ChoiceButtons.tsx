import { Button } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { GameChoice } from "../../api/vocabulary";

interface ChoiceButtonsProps {
  choices: readonly GameChoice[];
  disabled?: boolean;
  /** Set when the buttons replace the control the learner just used. */
  takeFocus?: boolean;
  onChoose: (text: string) => void;
}

export function ChoiceButtons({ choices, disabled, takeFocus, onChoose }: ChoiceButtonsProps) {
  const { t } = useTranslation("games");
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (takeFocus === true) {
      first.current?.focus();
    }
  }, [takeFocus]);
  return (
    <div className="game-choices" role="group" aria-label={t("catch.choices")}>
      {choices.map((choice, index) => (
        <Button
          key={choice.text}
          {...(index === 0 ? { ref: first } : {})}
          variant="secondary"
          disabled={disabled}
          onClick={() => {
            onChoose(choice.text);
          }}
          onKeyDown={(event) => {
            // A held Enter that opened the choices must not also pick one.
            if (event.repeat) {
              event.preventDefault();
            }
          }}
        >
          <span className="game-choices__number">{index + 1}</span> {choice.text}
        </Button>
      ))}
    </div>
  );
}
