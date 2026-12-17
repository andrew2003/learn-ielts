import { Notice } from "@learn-ielts/ui";
import { useEffect, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { useLocation } from "react-router";

export interface AddedWordsState {
  addedWords: string[];
}

function AddedWordsText({ words }: { words: string[] }) {
  const { t } = useTranslation("diagnosis");
  return (
    <Trans
      t={t}
      i18nKey="keywords.added"
      values={{ words: words.join(", ") }}
      components={{ en: <span lang="en" /> }}
    />
  );
}

/**
 * Says which words the question just saved sent to "My words". The status region stays on
 * the page and is filled only after it is mounted, so screen readers announce the change.
 */
export function AddedWords() {
  const location = useLocation();
  const state: unknown = location.state;
  const words = (state as Partial<AddedWordsState> | null)?.addedWords ?? [];
  const [announcedFor, setAnnouncedFor] = useState<string | null>(null);
  useEffect(() => {
    setAnnouncedFor(location.key);
  }, [location.key]);
  const shown = words.length > 0;
  return (
    <>
      {shown ? (
        <Notice kind="info">
          <AddedWordsText words={words} />
        </Notice>
      ) : null}
      <div className="ui-visually-hidden" role="status" data-testid="added-words-status">
        {shown && announcedFor === location.key ? <AddedWordsText words={words} /> : null}
      </div>
    </>
  );
}
