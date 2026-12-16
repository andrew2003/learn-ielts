import { Badge, Button, Notice, SegmentedControl, TextField } from "@learn-ielts/ui";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useSettings } from "../../../app/settings";
import { useBadgeTexts } from "../../library/TestRow";
import { useSegmentPlayer } from "../player/use-segment-player";
import type { PartLink } from "../player/segment-player";
import { ACCENTS, checkAnswer, nameHint } from "./extract";
import type { DrillItem } from "./extract";

const RATES = [0.75, 1, 1.25] as const;

export interface DrillItemViewProps {
  item: DrillItem;
  links: PartLink[] | undefined;
  refetchLinks: () => Promise<PartLink[] | undefined>;
  rate: number;
  onRate: (rate: number) => void;
  focusAnswer: boolean;
  onNext: (right: boolean, hinted: boolean) => void;
}

/** One sentence: listen, answer, then see the result and the sentence. */
export function DrillItemView(props: DrillItemViewProps) {
  const { item, links, refetchLinks, rate, onRate, focusAnswer, onNext } = props;
  const { t } = useTranslation("listening");
  const badge = useBadgeTexts();
  const { shortcuts } = useSettings();
  const { player, state } = useSegmentPlayer({ links, refetchLinks });
  const [answer, setAnswer] = useState("");
  const [right, setRight] = useState<boolean | null>(null);
  const [hinted, setHinted] = useState(false);
  const firstAnswer = useRef<HTMLInputElement>(null);
  const feedback = useRef<HTMLDivElement>(null);

  const replay = () => {
    void player.playSegment({ part: item.part, startMs: item.start_ms, endMs: item.end_ms });
  };
  const latestReplay = useRef(replay);
  latestReplay.current = replay;

  useEffect(() => {
    player.setRate(rate);
  }, [player, rate]);
  const focusOnMount = useRef(focusAnswer);
  useEffect(() => {
    if (focusOnMount.current) {
      firstAnswer.current?.focus();
    }
  }, []);
  useEffect(() => {
    if (right !== null) {
      feedback.current?.focus();
    }
  }, [right]);
  useEffect(() => {
    if (!shortcuts) {
      return undefined;
    }
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLInputElement && event.target.type === "text";
      if (typing || event.ctrlKey || event.metaKey || event.altKey) {
        return;
      }
      if (event.key.toLowerCase() === "r") {
        event.preventDefault();
        latestReplay.current();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
    };
  }, [shortcuts]);

  const choices: readonly string[] =
    item.kind === "traps" ? item.options : item.kind === "accents" ? ACCENTS : [];
  const choiceText = (value: string) =>
    item.kind === "accents" ? t(`drill.accent.${value}`) : value;
  const expected = () => {
    switch (item.kind) {
      case "numbers":
        return String(item.value);
      case "names":
        return item.name;
      case "spelling":
        return item.word;
      case "traps":
        return item.right;
      case "accents":
        return t(`drill.accent.${item.accent}`);
    }
  };
  const next = () => {
    onNext(right === true, hinted);
  };
  const hint = item.kind === "names" ? nameHint(item.name) : null;

  return (
    <div className="drill">
      <p className="drill-row">
        <span>{item.sectionTitle}</span>
        {item.aiMade ? <Badge tone="ai">{badge.source("ai_made")}</Badge> : null}
      </p>
      <div className="drill-row">
        <Button
          onClick={() => {
            if (state.playing) {
              player.pause();
            } else {
              replay();
            }
          }}
        >
          {state.playing ? t("drill.pause") : t("drill.play")}
        </Button>
        <Button variant="secondary" onClick={replay}>
          {t("drill.replay")}
        </Button>
        <SegmentedControl
          label={t("drill.speed")}
          value={String(rate)}
          onChange={(value) => {
            onRate(Number(value));
          }}
          options={RATES.map((value) => ({
            value: String(value),
            label: t("tool.rate", { rate: value }),
          }))}
        />
      </div>
      {state.error ? <p role="alert">{t("tool.audioError")}</p> : null}
      <form
        className="drill"
        onSubmit={(event) => {
          event.preventDefault();
          if (right !== null) {
            next();
          } else if (answer.trim() !== "") {
            setRight(checkAnswer(item, answer));
          }
        }}
      >
        {choices.length === 0 ? (
          <TextField
            ref={firstAnswer}
            label={t(`drill.answer.${item.kind}`)}
            value={answer}
            readOnly={right !== null}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            onChange={(event) => {
              setAnswer(event.target.value);
            }}
          />
        ) : (
          <fieldset className="drill-choices" disabled={right !== null}>
            <legend>{t(`drill.answer.${item.kind}`)}</legend>
            {choices.map((value, index) => (
              <label key={value}>
                <input
                  ref={index === 0 ? firstAnswer : undefined}
                  type="radio"
                  name="drill-answer"
                  checked={answer === value}
                  onChange={() => {
                    setAnswer(value);
                  }}
                />
                {choiceText(value)}
              </label>
            ))}
          </fieldset>
        )}
        {hint === null || right !== null ? null : hinted ? (
          <p role="status">{t("drill.hintText", { first: hint.first, length: hint.length })}</p>
        ) : (
          <Button
            variant="secondary"
            onClick={() => {
              setHinted(true);
              firstAnswer.current?.focus();
            }}
          >
            {t("drill.hint")}
          </Button>
        )}
        {right === null ? <Button type="submit">{t("drill.check")}</Button> : null}
      </form>
      {right === null ? null : (
        <div
          ref={feedback}
          className="drill"
          role="group"
          aria-label={t("drill.result")}
          tabIndex={-1}
          onKeyDown={(event) => {
            if (event.key === "Enter" && event.target === event.currentTarget) {
              event.preventDefault();
              next();
            }
          }}
        >
          <Notice kind={right ? "success" : "error"}>
            {right ? t("drill.right") : t("drill.wrong", { expected: expected() })}
          </Notice>
          <p lang="en">{item.text}</p>
          {item.kind === "accents" ? <p>{t(`drill.labelBy.${item.labelSource}`)}</p> : null}
          <Button onClick={next}>{t("drill.next")}</Button>
        </div>
      )}
      {shortcuts ? <p>{t("drill.keys")}</p> : null}
    </div>
  );
}
