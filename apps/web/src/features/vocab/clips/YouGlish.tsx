import { Button, TextField } from "@learn-ielts/ui";
import { useEffect, useId, useRef, useState } from "react";
import type { SyntheticEvent } from "react";
import { useTranslation } from "react-i18next";

import type { Card } from "../../../api/vocabulary";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { useMediaQuery } from "../../import/review/use-media-query";
import type { Accent } from "./HeardSection";
import { SaveOutcome } from "./SaveOutcome";
import { useSaveSentence } from "./use-save-sentence";
import { COMPONENTS, loadYouGlish, youglishEnv } from "./youglish-env";
import type { YouGlishWidget } from "./youglish-env";

const YOUGLISH_ACCENT: Record<Accent, string> = {
  british: "uk",
  american: "us",
  australian: "aus",
};
const WIDE = "(min-width: 768px)";
const MIN_SHORT_SIDE = 600;
const MAX_SENTENCE = 500;

interface YouGlishProps {
  allowed: boolean;
  card: Card;
  accent: Accent | null;
  onCard: (card: Card) => void;
  onLocked: () => void;
}

/**
 * The widget as YouGlish ships it. Nothing is read from it: no listener is registered and nothing
 * it shows reaches the app.
 */
function Player({
  word,
  accent,
  onFail,
}: {
  word: string;
  accent: Accent | null;
  onFail: () => void;
}) {
  const { t } = useTranslation("vocab");
  const holder = useRef<HTMLDivElement>(null);
  const id = useId();
  const [widget, setWidget] = useState<YouGlishWidget | null>(null);
  const failed = useRef(onFail);
  failed.current = onFail;

  useEffect(() => {
    const box = holder.current;
    let gone = false;
    let made: YouGlishWidget | null = null;
    loadYouGlish().then(
      (api) => {
        if (gone || box === null) {
          return;
        }
        // The widget replaces this element, so React must not own it.
        const target = document.createElement("div");
        target.id = `youglish-${id}`;
        box.appendChild(target);
        made = new api.Widget(target.id, { components: COMPONENTS });
        setWidget(made);
      },
      () => {
        if (!gone) {
          failed.current();
        }
      },
    );
    return () => {
      gone = true;
      made?.close();
      box?.replaceChildren();
      setWidget(null);
    };
  }, [id]);

  useEffect(() => {
    if (widget === null) {
      return;
    }
    if (accent === null) {
      widget.fetch(word, "english");
    } else {
      widget.fetch(word, "english", YOUGLISH_ACCENT[accent]);
    }
  }, [widget, word, accent]);

  return (
    <>
      {widget === null ? <p role="status">{t("youglish.loading")}</p> : null}
      <div ref={holder} className="vocab-youglish" />
      <p>{t("youglish.powered")}</p>
    </>
  );
}

function Block({ card, accent, onCard, onLocked, onFail }: YouGlishProps & { onFail: () => void }) {
  const { t } = useTranslation("vocab");
  const titleId = useId();
  const [shown, setShown] = useState(false);
  const [typed, setTyped] = useState("");
  const save = useSaveSentence(card.id, onCard, onLocked);

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    const sentence = typed.trim();
    if (sentence === "" || save.busy) {
      return;
    }
    void save.save({ sentence, source_kind: "manual" }).then((ok) => {
      if (ok) {
        setTyped("");
      }
    });
  };

  return (
    <section className="vocab-card" aria-labelledby={titleId}>
      <h3 id={titleId}>{t("youglish.title")}</h3>
      {shown ? (
        <>
          <Player word={card.headword} accent={accent} onFail={onFail} />
          <form className="vocab-stack" onSubmit={submit}>
            <TextField
              label={t("youglish.typed")}
              value={typed}
              maxLength={MAX_SENTENCE}
              onChange={(event) => {
                setTyped(event.target.value);
              }}
            />
            <div>
              <Button
                variant="secondary"
                type="submit"
                loading={save.busy}
                disabled={typed.trim() === ""}
              >
                {t("youglish.save")}
              </Button>
            </div>
          </form>
          <SaveOutcome state={save.outcome?.state ?? null} />
        </>
      ) : (
        <>
          <p>{t("youglish.notice")}</p>
          <p className="vocab-row">
            <a
              className="vocab-tap"
              href="https://www.youtube.com/t/terms"
              target="_blank"
              rel="noopener noreferrer"
            >
              {t("youglish.youtube")}
            </a>
            <a
              className="vocab-tap"
              href="https://policies.google.com/privacy"
              target="_blank"
              rel="noopener noreferrer"
            >
              {t("youglish.privacy")}
            </a>
          </p>
          <div>
            <Button
              variant="secondary"
              onClick={() => {
                setShown(true);
              }}
            >
              {t("youglish.show")}
            </Button>
          </div>
        </>
      )}
    </section>
  );
}

/** Only in a browser on a computer or tablet, when the server allows it and the device is online. */
export function YouGlish(props: YouGlishProps) {
  const online = useOnlineStatus();
  const wide = useMediaQuery(WIDE, false);
  const [failed, setFailed] = useState(false);
  const fits = wide && !youglishEnv.standalone() && youglishEnv.shortSide() >= MIN_SHORT_SIDE;
  return props.allowed && online && fits && !failed ? (
    <Block
      {...props}
      onFail={() => {
        setFailed(true);
      }}
    />
  ) : null;
}
