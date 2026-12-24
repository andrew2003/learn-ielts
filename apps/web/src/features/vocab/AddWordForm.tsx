import { Button, CheckboxField, Notice, TextField } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import type { SyntheticEvent } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type {
  CardContextInput,
  CreateCardRequest,
  DictionaryEntry,
  DictionaryLookup,
} from "../../api/vocabulary";
import { useSettings } from "../../app/settings";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { isCambridgeUrl } from "./cambridge";
import { ExamLocked } from "./ExamLocked";
import { intentKeys } from "./intent";
import { isLocked, lockVocab, onExamFound, orLocked, vocabKeys } from "./query";
import { meaningOf, posKey } from "./text";

const MAX_WORD = 100;
const MAX_LOOKUP = 60;
const MAX_MEANING = 500;
const MAX_SENTENCE = 500;

interface Choice {
  headword: string;
  senseId: string;
}

type Saved = { cardId: string; merged: boolean };
type Problem = "lookupFailed" | "saveFailed" | "lookupAgain";

function Entry({
  entry,
  chosen,
  onChoose,
}: {
  entry: DictionaryEntry;
  chosen: Choice | null;
  onChoose: (choice: Choice) => void;
}) {
  const { t } = useTranslation("vocab");
  const { language } = useSettings();
  const ipa = entry.ipa_uk ?? entry.ipa_us;
  return (
    <div className="vocab-stack">
      <p>
        <strong>{entry.headword}</strong> <em>{t(posKey(entry.pos))}</em>{" "}
        {ipa === null ? null : <span>/{ipa}/</span>}
      </p>
      {entry.senses.map((sense) => (
        <label key={sense.sense_id} className="vocab-choice">
          <input
            type="radio"
            name="sense"
            checked={chosen?.senseId === sense.sense_id}
            onChange={() => {
              onChoose({ headword: entry.headword, senseId: sense.sense_id });
            }}
          />
          <span>
            {meaningOf(sense.meaning, language)?.text ?? t("noMeaning")}
            {sense.cefr === null ? null : ` (${sense.cefr})`}
            {sense.examples.map((example) => (
              <span key={example} className="vocab-muted vocab-block">
                {example}
              </span>
            ))}
          </span>
        </label>
      ))}
      {isCambridgeUrl(entry.cambridge_url) ? (
        <a
          className="vocab-tap"
          href={entry.cambridge_url}
          target="_blank"
          rel="noopener noreferrer"
        >
          {t("add.cambridge")}
        </a>
      ) : null}
    </div>
  );
}

export interface AddWordFormProps {
  onLeave?: () => void;
  /** Filled in and looked up as soon as the form opens. */
  initialWord?: string | undefined;
  /** Where the word was met; its sentence can still be edited. */
  context?: CardContextInput | undefined;
}

export function AddWordForm({ onLeave, initialWord = "", context }: AddWordFormProps) {
  const { t } = useTranslation("vocab");
  const api = useApi();
  const queries = useQueryClient();
  const [write] = useState(intentKeys);
  const [word, setWord] = useState(initialWord);
  const [meaning, setMeaning] = useState("");
  const [sentence, setSentence] = useState(context?.sentence ?? "");
  // The place belongs to the word the form was opened with, not to the next one.
  const [place, setPlace] = useState(context);
  const [useMemory, setUseMemory] = useState(false);
  const [found, setFound] = useState<DictionaryLookup | null>(null);
  const [choice, setChoice] = useState<Choice | null>(null);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [saved, setSaved] = useState<Saved | null>(null);
  const [locked, setLocked] = useState(false);
  const [looking, setLooking] = useState(false);
  const [saving, setSaving] = useState(false);
  const wordField = useRef<HTMLInputElement>(null);
  const online = useOnlineStatus();

  useEffect(
    () =>
      onExamFound(() => {
        setFound(null);
        setChoice(null);
        setLocked(true);
      }),
    [],
  );

  const lookUp = async (text: string) => {
    const q = text.trim().slice(0, MAX_LOOKUP);
    // The dictionary needs a connection; the word can still be saved by hand.
    if (q === "" || !navigator.onLine) {
      return;
    }
    setLooking(true);
    setProblem(null);
    setSaved(null);
    setChoice(null);
    try {
      const result = await orLocked(api.lookupWord(q));
      if (isLocked(result)) {
        await lockVocab(queries);
      } else {
        setFound(result);
      }
    } catch {
      setFound(null);
      setProblem("lookupFailed");
    } finally {
      setLooking(false);
    }
  };

  const openedWith = useRef(false);
  useEffect(() => {
    if (!openedWith.current && initialWord !== "") {
      openedWith.current = true;
      void lookUp(initialWord);
    }
  });

  const save = async () => {
    const headword = word.trim();
    if (headword === "" || saving) {
      return;
    }
    const body: CreateCardRequest = {
      headword: choice?.headword ?? headword,
      ...(choice === null ? {} : { sense_id: choice.senseId }),
      ...(meaning.trim() === "" ? {} : { meaning_vi: meaning.trim() }),
      ...(sentence.trim() === ""
        ? {}
        : {
            context: {
              ...(place ?? { source_kind: "manual" as const }),
              sentence: sentence.trim(),
            },
          }),
      ...(useMemory ? { use_memory: true } : {}),
    };
    setSaving(true);
    setProblem(null);
    setSaved(null);
    try {
      const result = await orLocked(write(body, (key) => api.createCard(body, key)));
      if (isLocked(result)) {
        await lockVocab(queries);
        return;
      }
      setSaved(
        "merged_into" in result
          ? { cardId: result.merged_into, merged: true }
          : { cardId: result.id, merged: false },
      );
      setWord("");
      setMeaning("");
      setSentence("");
      setPlace(undefined);
      setUseMemory(false);
      setFound(null);
      setChoice(null);
      // "Save" is disabled again now: the focus is ready for the next word.
      wordField.current?.focus();
      await queries.invalidateQueries({ queryKey: vocabKeys.all });
    } catch (error) {
      if (error instanceof ApiError && error.errors.some((item) => item.code === "UNKNOWN_SENSE")) {
        setFound(null);
        setChoice(null);
        setProblem("lookupAgain");
      } else {
        setProblem("saveFailed");
      }
    } finally {
      setSaving(false);
    }
  };

  if (locked) {
    return <ExamLocked />;
  }
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    void lookUp(word);
  };
  return (
    <div className="vocab-stack">
      <form className="vocab-stack" onSubmit={submit}>
        <TextField
          ref={wordField}
          label={t("add.word")}
          value={word}
          maxLength={MAX_WORD}
          autoComplete="off"
          onChange={(event) => {
            setWord(event.target.value);
            setFound(null);
            setChoice(null);
          }}
        />
        <div>
          <Button variant="secondary" type="submit" loading={looking} disabled={!online}>
            {t("add.lookup")}
          </Button>
        </div>
        {online ? null : <p className="vocab-muted">{t("add.offline")}</p>}
      </form>
      {looking ? <p role="status">{t("add.looking")}</p> : null}
      {problem === null ? null : <Notice kind="error">{t(`add.${problem}`)}</Notice>}
      {found === null ? null : (
        <fieldset className="vocab-stack vocab-fieldset">
          <legend>{t("add.senses")}</legend>
          {found.entries.length === 0 ? <p>{t("add.none")}</p> : null}
          {found.entries.map((entry) => (
            <Entry
              key={`${entry.headword}:${entry.pos}`}
              entry={entry}
              chosen={choice}
              onChoose={setChoice}
            />
          ))}
          {found.suggestions.length === 0 ? null : (
            <div className="vocab-row">
              <span>{t("add.suggestions")}</span>
              {found.suggestions.map((suggestion) => (
                <Button
                  key={suggestion}
                  variant="secondary"
                  onClick={() => {
                    setWord(suggestion);
                    void lookUp(suggestion);
                  }}
                >
                  {suggestion}
                </Button>
              ))}
            </div>
          )}
          {found.attribution.length === 0 ? null : (
            <div className="vocab-muted">
              <p>{t("add.sources")}</p>
              <ul>
                {found.attribution.map((credit) => (
                  <li key={credit.source}>
                    <a href={credit.url} target="_blank" rel="noopener noreferrer">
                      {credit.source}
                    </a>{" "}
                    <span>{credit.licence}</span>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </fieldset>
      )}
      <TextField
        label={t("add.meaning")}
        value={meaning}
        maxLength={MAX_MEANING}
        onChange={(event) => {
          setMeaning(event.target.value);
        }}
      />
      <TextField
        label={t("add.sentence")}
        value={sentence}
        maxLength={MAX_SENTENCE}
        onChange={(event) => {
          setSentence(event.target.value);
        }}
      />
      <CheckboxField
        label={t("add.useMemory")}
        checked={useMemory}
        onChange={(event) => {
          setUseMemory(event.target.checked);
        }}
      />
      <div>
        <Button loading={saving} disabled={word.trim() === ""} onClick={() => void save()}>
          {t("add.save")}
        </Button>
      </div>
      {saved === null ? null : (
        <p role="status" className="vocab-row">
          <span>{t(saved.merged ? "add.merged" : "add.saved")}</span>
          <Link className="vocab-tap" to={`/vocabulary/words/${saved.cardId}`} onClick={onLeave}>
            {t("add.openCard")}
          </Link>
        </p>
      )}
    </div>
  );
}
