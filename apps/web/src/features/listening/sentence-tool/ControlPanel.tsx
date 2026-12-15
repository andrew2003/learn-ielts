import { Button, CheckboxField, SelectField } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { LoopProblem } from "./sentence-state";
import { RATES } from "./tool-settings";

export interface ControlPanelProps {
  playing: boolean;
  hasCurrent: boolean;
  hasPrevious: boolean;
  hasNext: boolean;
  repeat: boolean;
  rate: number;
  showText: boolean;
  hasTranslation: boolean;
  showTranslation: boolean;
  aSet: boolean;
  bSet: boolean;
  looping: boolean;
  problem: LoopProblem | null;
  onToggle: () => void;
  onPrevious: () => void;
  onNext: () => void;
  onRepeat: () => void;
  onRate: (rate: number) => void;
  onSetA: () => void;
  onSetB: () => void;
  onClearLoop: () => void;
  onShowText: (on: boolean) => void;
  onShowTranslation: (on: boolean) => void;
  onHelp: () => void;
}

export function ControlPanel(props: ControlPanelProps) {
  const { t } = useTranslation("listening");
  return (
    <div className="tool-panel" role="group" aria-label={t("tool.controls")}>
      <div className="tool-panel__row">
        <Button onClick={props.onToggle}>{props.playing ? t("tool.pause") : t("tool.play")}</Button>
        <Button variant="secondary" disabled={!props.hasPrevious} onClick={props.onPrevious}>
          {t("tool.previous")}
        </Button>
        <Button variant="secondary" disabled={!props.hasNext} onClick={props.onNext}>
          {t("tool.next")}
        </Button>
        <Button variant="secondary" aria-pressed={props.repeat} onClick={props.onRepeat}>
          {props.repeat ? t("tool.repeatOn") : t("tool.repeatOff")}
        </Button>
        <SelectField
          label={t("tool.speed")}
          value={String(props.rate)}
          onChange={(event) => {
            props.onRate(Number(event.target.value));
          }}
        >
          {RATES.map((rate) => (
            <option key={rate} value={String(rate)}>
              {t("tool.rate", { rate })}
            </option>
          ))}
        </SelectField>
      </div>
      <div className="tool-panel__row">
        <Button
          variant="secondary"
          aria-pressed={props.aSet}
          disabled={!props.hasCurrent}
          onClick={props.onSetA}
        >
          {t("tool.setA")}
        </Button>
        <Button
          variant="secondary"
          aria-pressed={props.bSet}
          disabled={!props.hasCurrent}
          onClick={props.onSetB}
        >
          {t("tool.setB")}
        </Button>
        <Button
          variant="secondary"
          disabled={!props.aSet && !props.bSet}
          onClick={props.onClearLoop}
        >
          {t("tool.clearLoop")}
        </Button>
        {props.looping ? <span>{t("tool.looping")}</span> : null}
        <Button variant="secondary" onClick={props.onHelp}>
          {t("tool.keyHelp")}
        </Button>
      </div>
      {props.problem === null ? null : (
        <p role="alert" className="tool-panel__problem">
          {t(`tool.problem.${props.problem}`)}
        </p>
      )}
      <div className="tool-panel__row">
        <CheckboxField
          label={t("tool.showText")}
          checked={props.showText}
          onChange={(event) => {
            props.onShowText(event.target.checked);
          }}
        />
        {props.hasTranslation ? (
          <CheckboxField
            label={t("tool.showTranslation")}
            checked={props.showTranslation}
            onChange={(event) => {
              props.onShowTranslation(event.target.checked);
            }}
          />
        ) : null}
      </div>
    </div>
  );
}
