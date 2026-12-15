import { Button } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { CompareMode } from "./use-compare";
import type { Take } from "./takes";

export interface TakeListProps {
  takes: readonly Take[];
  mode: CompareMode;
  onPlay: (take: Take) => void;
  onBoth: (take: Take) => void;
  onRemove: (take: Take) => void;
}

const WORDS = ["first", "second", "third"] as const;

export function TakeList({ takes, mode, onPlay, onBoth, onRemove }: TakeListProps) {
  const { t } = useTranslation("listening");
  return (
    <ul className="shadow-takes" aria-label={t("shadow.takes")}>
      {takes.map((take, at) => {
        const name = t("shadow.takeName", { which: t(`shadow.ordinal.${WORDS[at] ?? "third"}`) });
        return (
          <li key={take.id} className="shadow-row">
            <span>{name}</span>
            <Button
              variant="secondary"
              aria-label={t("shadow.playTake", { name })}
              onClick={() => {
                onPlay(take);
              }}
            >
              {t("shadow.play")}
            </Button>
            <Button
              variant="secondary"
              aria-label={t("shadow.playBoth", { name })}
              onClick={() => {
                onBoth(take);
              }}
            >
              {t("shadow.both")}
            </Button>
            <Button
              variant="danger-text"
              aria-label={t("shadow.removeTake", { name })}
              onClick={() => {
                onRemove(take);
              }}
            >
              {t("shadow.remove")}
            </Button>
          </li>
        );
      })}
      {mode === "idle" ? null : <li role="status">{t(`shadow.playing.${mode}`)}</li>}
    </ul>
  );
}
