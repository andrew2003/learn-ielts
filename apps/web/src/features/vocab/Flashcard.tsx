import { Badge, Button, Icon } from "@learn-ielts/ui";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type { CardField, ReviewRating } from "../../api/vocabulary";
import { useSettings } from "../../app/settings";
import { systemClock } from "../import/review/audio-env";
import type { Turn } from "./session";
import { dueText, meaningOf, posKey } from "./text";
import { useWordAudio } from "./use-word-audio";

export const RATINGS: readonly ReviewRating[] = ["again", "hard", "good", "easy"];

export interface FlashcardProps {
  turn: Turn;
  side: "front" | "back";
  onFlip: () => void;
  onRate: (rating: ReviewRating, elapsedMs: number) => void;
}

export function Flashcard({ turn, side, onFlip, onRate }: FlashcardProps) {
  const { t } = useTranslation("vocab");
  const { language, shortcuts } = useSettings();
  const { face, memory, card_id: cardId } = turn.item;
  const url = face.audio_uk_url ?? face.audio_us_url;
  const audio = useWordAudio(
    memory === "listen" || side === "back" ? url : null,
    memory === "listen",
  );
  const [shownAt] = useState(() => systemClock.now());
  const heading = useRef<HTMLHeadingElement>(null);
  const show = useRef<HTMLButtonElement>(null);
  const given = useRef(false);
  const meaning = meaningOf(face.meaning, language);
  const hasSound = url !== null && !audio.failed;

  const rate = (rating: ReviewRating) => {
    if (side !== "back" || given.current) {
      return;
    }
    given.current = true;
    onRate(rating, Math.max(systemClock.now() - shownAt, 0));
  };

  useEffect(() => {
    given.current = false;
    if (side === "front" && !shortcuts) {
      show.current?.focus();
    } else {
      heading.current?.focus();
    }
  }, [side, shortcuts]);

  const keys = useRef<(event: KeyboardEvent) => void>(() => undefined);
  keys.current = (event) => {
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (
      event.repeat ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      target?.closest("input, textarea, select, [contenteditable], [role=dialog]")
    ) {
      return;
    }
    const rating = RATINGS[Number(event.key) - 1];
    if (rating !== undefined) {
      rate(rating);
    } else if (event.key.toLowerCase() === "r") {
      audio.play();
    } else if (
      (event.key === " " || event.key === "Enter") &&
      side === "front" &&
      !target?.closest("button, a[href], [role=button], [role=tab]")
    ) {
      onFlip();
    } else {
      return;
    }
    event.preventDefault();
  };
  useEffect(() => {
    if (!shortcuts) {
      return undefined;
    }
    const onKey = (event: KeyboardEvent) => {
      keys.current(event);
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
    };
  }, [shortcuts]);

  const playButton =
    url === null ? null : (
      <div>
        <Button variant="secondary" onClick={audio.play}>
          <Icon name="play" /> {t("audio.play")}
        </Button>
      </div>
    );
  const label = (field: CardField) =>
    face.ai_fields.includes(field) ? <Badge tone="ai">{t("card.source.ai")}</Badge> : null;

  if (side === "front") {
    const asksBySound = memory === "listen" && hasSound;
    const asksByMeaning = memory === "use" && meaning !== null;
    return (
      <div className="vocab-card">
        <h2 ref={heading} tabIndex={-1}>
          {asksBySound
            ? t("session.recall")
            : asksByMeaning
              ? t("session.recallUse")
              : face.headword}
        </h2>
        {asksByMeaning ? <p className="vocab-big">{meaning.text}</p> : null}
        {memory === "read" && face.pos !== null ? <p>{t(posKey(face.pos))}</p> : null}
        {memory === "listen" ? playButton : null}
        <div>
          <Button ref={show} onClick={onFlip}>
            {t("session.show")}
          </Button>
        </div>
      </div>
    );
  }

  const ipaField: CardField = face.ipa_uk !== null ? "ipa_uk" : "ipa_us";
  const ipa = face.ipa_uk ?? face.ipa_us;
  return (
    <div className="vocab-card">
      <h2 ref={heading} tabIndex={-1}>
        {t("session.answer")}
      </h2>
      <h3 className="vocab-big">{face.headword}</h3>
      <p className="vocab-row">
        {face.pos === null ? null : (
          <>
            <em>{t(posKey(face.pos))}</em>
            {label("pos")}
          </>
        )}
        {ipa === null ? null : (
          <>
            <span>/{ipa}/</span>
            {label(ipaField)}
          </>
        )}
      </p>
      {meaning === null ? (
        <p className="vocab-row">
          <span>{t("noMeaning")}</span>
          <Link
            className="vocab-tap"
            to={`/vocabulary/${turn.item.kind === "collocation" ? "collocations" : "words"}/${cardId}`}
          >
            {t("session.openCard")}
          </Link>
        </p>
      ) : (
        <p className="vocab-row">
          <span>{meaning.text}</span>
          {label(meaning.field)}
        </p>
      )}
      {face.sentence === null ? null : <p>{face.sentence}</p>}
      {face.image_url === null ? null : (
        <img
          className="vocab-image"
          src={face.image_url}
          alt={t("session.imageAlt", { word: face.headword })}
        />
      )}
      {playButton}
      <div className="vocab-ratings" role="group" aria-label={t("session.rate")}>
        {RATINGS.map((rating) => (
          <Button
            key={rating}
            variant="secondary"
            onClick={() => {
              rate(rating);
            }}
          >
            <strong>{t(`rating.${rating}`)}</strong>
            {turn.repeat > 0 || turn.item.next_due === undefined ? null : (
              <span className="vocab-muted">
                {dueText(turn.item.next_due[rating], systemClock.now(), language)}
              </span>
            )}
          </Button>
        ))}
      </div>
    </div>
  );
}
