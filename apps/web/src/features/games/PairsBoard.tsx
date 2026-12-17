import { Button, Icon, VisuallyHidden } from "@learn-ielts/ui";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useSettings } from "../../app/settings";
import { systemClock } from "../import/review/audio-env";
import type { Board, Pair } from "./pairs";
import { useGameHeading } from "./use-game";
import "./games.css";

const LETTERS = "abcdef";

interface PairsBoardProps<K> {
  board: Board<K>;
  /** Sent once per word, when it is matched. */
  onMatch: (key: K, firstTry: boolean, elapsedMs: number) => void;
  onNext: () => void;
}

interface Message {
  right: boolean;
  word: string;
  synonym: string;
}

export function PairsBoard<K extends string | number>({
  board,
  onMatch,
  onNext,
}: PairsBoardProps<K>) {
  const { t } = useTranslation("games");
  const { shortcuts } = useSettings();
  const [selected, setSelected] = useState<K | null>(null);
  const [matched, setMatched] = useState<ReadonlySet<K>>(new Set());
  const [message, setMessage] = useState<Message | null>(null);
  const missed = useRef(new Set<K>());
  const done = useRef(new Set<K>());
  const [shownAt] = useState(() => systemClock.now());
  const since = useRef(shownAt);
  const heading = useGameHeading();
  const words = useRef(new Map<K, HTMLButtonElement>());
  const next = useRef<HTMLButtonElement>(null);
  const finished = matched.size === board.pairs.length;
  const column = board.order.flatMap((key) => board.pairs.filter((pair) => pair.key === key));

  const pick = (pair: Pair<K> | undefined) => {
    if (pair !== undefined && !done.current.has(pair.key)) {
      setSelected(pair.key);
    }
  };
  const match = (pair: Pair<K> | undefined) => {
    const word = board.pairs.find((other) => other.key === selected);
    if (pair === undefined || word === undefined || done.current.has(pair.key)) {
      return;
    }
    const right = pair.key === word.key;
    setMessage({ right, word: word.headword, synonym: pair.synonym });
    setSelected(null);
    if (!right) {
      missed.current.add(word.key);
      return;
    }
    done.current.add(word.key);
    setMatched(new Set(done.current));
    const now = systemClock.now();
    onMatch(word.key, !missed.current.has(word.key), Math.max(now - since.current, 0));
    since.current = now;
    const open = board.pairs.find((other) => !done.current.has(other.key));
    if (open !== undefined) {
      words.current.get(open.key)?.focus();
    }
  };

  useEffect(() => {
    if (finished) {
      next.current?.focus();
    }
  }, [finished]);

  const keys = useRef<(event: KeyboardEvent) => void>(() => undefined);
  keys.current = (event) => {
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (
      event.repeat ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      target?.closest("input, textarea, select, [role=dialog]")
    ) {
      return;
    }
    const letter = event.key.length === 1 ? LETTERS.indexOf(event.key.toLowerCase()) : -1;
    const word = board.pairs[Number(event.key) - 1];
    if (event.key === "Escape") {
      setSelected(null);
    } else if (word !== undefined) {
      pick(word);
    } else if (letter >= 0 && column[letter] !== undefined) {
      match(column[letter]);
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

  const mark = (key: K) =>
    matched.has(key) ? (
      <>
        <Icon name="success" />
        <VisuallyHidden>{t("pairs.matched")}</VisuallyHidden>
      </>
    ) : null;

  return (
    <div className="vocab-stack">
      <h2 ref={heading} tabIndex={-1}>
        {t("pairs.title")}
      </h2>
      <p className="vocab-muted">{t(shortcuts ? "pairs.hintKeys" : "pairs.hint")}</p>
      <div className="game-pairs">
        <div className="game-pairs__column" role="group" aria-label={t("pairs.words")}>
          {board.pairs.map((pair, index) => (
            <Button
              key={pair.key}
              ref={(node) => {
                if (node === null) {
                  words.current.delete(pair.key);
                } else {
                  words.current.set(pair.key, node);
                }
              }}
              variant={selected === pair.key ? "primary" : "secondary"}
              aria-pressed={selected === pair.key}
              disabled={matched.has(pair.key)}
              onClick={() => {
                pick(pair);
              }}
            >
              {mark(pair.key)}
              <span className="game-choices__number">{index + 1}</span> {pair.headword}
            </Button>
          ))}
        </div>
        <div className="game-pairs__column" role="group" aria-label={t("pairs.synonyms")}>
          {column.map((pair, index) => (
            <Button
              key={pair.key}
              variant="secondary"
              disabled={matched.has(pair.key)}
              onClick={() => {
                match(pair);
              }}
            >
              {mark(pair.key)}
              <span className="game-choices__number">{LETTERS[index]}</span> {pair.synonym}
            </Button>
          ))}
        </div>
      </div>
      <p role="status" className="vocab-row game-pairs__status">
        {message === null ? null : (
          <>
            <Icon name={message.right ? "success" : "error"} />
            <span>
              {t(message.right ? "pairs.right" : "pairs.wrong", {
                word: message.word,
                synonym: message.synonym,
              })}
            </span>
          </>
        )}
      </p>
      {finished ? (
        <div>
          <Button
            ref={next}
            onClick={onNext}
            onKeyDown={(event) => {
              if (event.repeat) {
                event.preventDefault();
              }
            }}
          >
            {t("result.next")}
          </Button>
        </div>
      ) : null}
    </div>
  );
}
