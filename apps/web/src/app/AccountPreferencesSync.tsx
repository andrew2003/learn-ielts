import { skipToken, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";

import { useApi } from "../api/context";
import type { Me } from "../api/client";
import { ME_KEY } from "../api/session";
import { uuidv7 } from "../api/uuid";
import { i18n } from "../i18n/setup";
import type { Language } from "../i18n/setup";
import { useSettings } from "./settings";
import { useToast } from "./toast";

/** Keeps the language of the account and the language chosen on this device in step. Renders nothing. */
export function AccountPreferencesSync() {
  const api = useApi();
  const queryClient = useQueryClient();
  const toast = useToast();
  const { language, setLanguage, languageChoices } = useSettings();
  // Watches the cache only: this component never asks the server who is signed in.
  const me = useQuery<Me | null>({ queryKey: ME_KEY, queryFn: skipToken }).data ?? null;
  const userId = me?.id ?? null;

  const latest = useRef<Language>(language);
  latest.current = language;
  const state = useRef({ language, languageChoices, locale: me?.locale ?? null, userId });
  state.current = { language, languageChoices, locale: me?.locale ?? null, userId };
  const handled = useRef({ userId: null as string | null, choices: 0 });

  const save = useRef<(value: Language) => void>(() => undefined);
  save.current = (value: Language) => {
    api
      .updateMe({ locale: value }, uuidv7())
      .then((updated) => {
        if (latest.current === value) {
          queryClient.setQueryData(ME_KEY, updated);
        }
      })
      .catch(() => {
        if (latest.current === value) {
          toast(i18n.t("preferences.notSaved", { ns: "app" }));
        }
      });
  };

  useEffect(() => {
    const current = state.current;
    if (current.userId !== null && handled.current.userId !== current.userId) {
      handled.current.userId = current.userId;
      handled.current.choices = current.languageChoices;
      if (current.locale !== null && current.locale !== current.language) {
        if (current.languageChoices > 0) {
          save.current(current.language);
        } else {
          setLanguage(current.locale, { remember: true, chosen: false });
        }
      }
    }
    if (current.userId === null) {
      handled.current.userId = null;
    }
  }, [userId, setLanguage]);

  useEffect(() => {
    const current = state.current;
    if (languageChoices > handled.current.choices) {
      handled.current.choices = languageChoices;
      if (current.userId !== null) {
        save.current(current.language);
      }
    }
  }, [languageChoices]);

  return null;
}
