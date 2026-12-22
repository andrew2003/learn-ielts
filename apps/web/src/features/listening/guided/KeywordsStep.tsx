import { Button, CheckboxField } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../../api/context";
import type { GuidedSession } from "../../../api/daily";
import { useActionKeys } from "../../../api/use-action-keys";
import { useExplainLanguages } from "../../grammar/explain-lang";
import { localized } from "../../grammar/text";
import { isExamError, vocabKeys } from "../../vocab/query";

type Keyword = GuidedSession["keywords"][number];

const autoKey = (userId: string) => `learn-ielts.auto-add.${userId}`;
const addedId = (headword: string) => `guided-added-${headword}`;

function readAuto(userId: string): boolean {
  try {
    return localStorage.getItem(autoKey(userId)) === "on";
  } catch {
    return false;
  }
}

function writeAuto(userId: string, on: boolean): void {
  try {
    localStorage.setItem(autoKey(userId), on ? "on" : "off");
  } catch {
    // The choice then lasts for this visit only.
  }
}

interface Props {
  words: Keyword[];
  userId: string;
  offline: boolean;
  onLocked: () => void;
}

export function KeywordsStep({ words, userId, offline, onLocked }: Props) {
  const { t } = useTranslation("guided");
  const api = useApi();
  const queryClient = useQueryClient();
  const languages = useExplainLanguages();
  const once = useActionKeys();
  const [auto, setAuto] = useState(() => readAuto(userId));
  const [added, setAdded] = useState<ReadonlySet<string>>(new Set());
  const [failed, setFailed] = useState<ReadonlySet<string>>(new Set());
  const sending = useRef(new Set<string>());
  const tried = useRef(new Set<string>());
  const wanted = useRef(auto);
  const pressed = useRef<string | null>(null);

  // The pressed button goes away, so the line that replaces it takes the focus.
  useEffect(() => {
    const headword = pressed.current;
    if (headword !== null && added.has(headword)) {
      pressed.current = null;
      document.getElementById(addedId(headword))?.focus();
    }
  }, [added]);

  const add = useCallback(
    async (word: Keyword) => {
      const { headword, meaning } = word;
      if (sending.current.has(headword)) {
        return;
      }
      sending.current.add(headword);
      tried.current.add(headword);
      try {
        await once(headword, (key) =>
          api.createCard(
            {
              headword,
              ...(meaning.vi === null ? {} : { meaning_vi: meaning.vi }),
              ...(meaning.en === null ? {} : { meaning_en: meaning.en }),
            },
            key,
          ),
        );
        setAdded((held) => new Set(held).add(headword));
        setFailed((held) => new Set([...held].filter((entry) => entry !== headword)));
        void queryClient.invalidateQueries({ queryKey: vocabKeys.all });
      } catch (error) {
        if (isExamError(error)) {
          onLocked();
        }
        setFailed((held) => new Set(held).add(headword));
      } finally {
        sending.current.delete(headword);
      }
    },
    [api, once, onLocked, queryClient],
  );

  useEffect(() => {
    if (!auto || offline) {
      return;
    }
    const queue = words.filter(
      (word) => word.card_id === null && !tried.current.has(word.headword),
    );
    for (const word of queue) {
      tried.current.add(word.headword);
    }
    void (async () => {
      for (const word of queue) {
        if (!wanted.current) {
          return;
        }
        await add(word);
      }
    })();
  }, [auto, offline, words, add]);

  if (words.length === 0) {
    return null;
  }
  return (
    <>
      <p>{t("keywords.lead")}</p>
      <CheckboxField
        label={t("keywords.auto")}
        checked={auto}
        onChange={(event) => {
          wanted.current = event.target.checked;
          setAuto(event.target.checked);
          writeAuto(userId, event.target.checked);
          if (!event.target.checked) {
            tried.current.clear();
          }
        }}
      />
      <ul className="guided-words">
        {words.map((word) => (
          <li key={word.headword}>
            <p className="guided-row">
              <strong lang="en">{word.headword}</strong>
              {localized(word.meaning, languages).map((meaning) => (
                <span key={meaning}>{meaning}</span>
              ))}
            </p>
            {word.card_id !== null ? (
              <p className="guided-muted">{t("keywords.known")}</p>
            ) : added.has(word.headword) ? (
              <p id={addedId(word.headword)} role="status" tabIndex={-1}>
                {t("keywords.added")}
              </p>
            ) : (
              <>
                <Button
                  variant="secondary"
                  disabled={offline}
                  onClick={() => {
                    pressed.current = word.headword;
                    void add(word);
                  }}
                >
                  {t("keywords.add", { word: word.headword })}
                </Button>
                {failed.has(word.headword) ? <p role="alert">{t("keywords.addFailed")}</p> : null}
              </>
            )}
          </li>
        ))}
      </ul>
      <p className="guided-muted">{t("keywords.credit")}</p>
    </>
  );
}
