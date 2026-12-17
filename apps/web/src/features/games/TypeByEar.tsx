import { Button, Icon } from "@learn-ielts/ui";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { systemClock } from "../import/review/audio-env";
import { useWordAudio } from "../vocab/use-word-audio";
import { TYPE_BY_EAR } from "./rate";
import type { GameProps } from "./types";
import { TypedForm } from "./TypedForm";
import { TypedResult } from "./TypedResult";
import { useCounting, useGameHeading, useGameKeys } from "./use-game";
import { useTypedAnswer } from "./use-typed-answer";
import "./games.css";

export function TypeByEar(props: GameProps) {
  const { data, timed, nextDue, onAnswer, onRerate, onUnplayable, onNext } = props;
  const { t } = useTranslation("games");
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const heading = useGameHeading();
  const counting = useCounting(timed);
  const audio = useWordAudio(data.audio_uk_url ?? data.audio_us_url, true, () => {
    setStartedAt((old) => old ?? systemClock.now());
  });
  const { answer, submit, rerate } = useTypedAnswer({
    headword: data.headword,
    startedAt,
    counting,
    timing: TYPE_BY_EAR,
    onAnswer,
    onRerate,
  });
  const answered = answer !== null;

  useEffect(() => {
    if (audio.failed && !answered) {
      onUnplayable();
    }
  }, [audio.failed, answered, onUnplayable]);
  useGameKeys({ answered, onNext });

  return (
    <div className="vocab-stack">
      <h2 ref={heading} tabIndex={-1}>
        {t("ear.title")}
      </h2>
      <div>
        <Button variant="secondary" onClick={audio.play}>
          <Icon name="play" /> {t(startedAt === null ? "ear.play" : "ear.replay")}
        </Button>
      </div>
      {audio.blocked && startedAt === null ? <p>{t("catch.pressPlay")}</p> : null}
      {answer === null ? (
        <TypedForm disabled={startedAt === null} onSubmit={submit} />
      ) : (
        <TypedResult
          data={data}
          answer={answer}
          nextDue={nextDue}
          onRate={rerate}
          onNext={onNext}
        />
      )}
    </div>
  );
}
