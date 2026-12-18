import { skipToken, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";

import { useApi } from "../../api/context";
import type { AccountSettings, Profile, SettingsInput, Versioned } from "../../api/profile";
import type { Me } from "../../api/client";
import { ME_KEY } from "../../api/session";
import { uuidv7 } from "../../api/uuid";
import { useSettings } from "../../app/settings";
import { useToast } from "../../app/toast";
import { i18n } from "../../i18n/setup";

export const PROFILE_KEY = ["profile"] as const;
export const SETTINGS_KEY = ["settings"] as const;
export const SAVE_KEY = ["settings", "save"] as const;

export const DEFAULT_ACCOUNT_SETTINGS: AccountSettings = {
  explain_lang: "vi",
  reminder_time: null,
  theme: "system",
  font_scale: 100,
  shortcuts: true,
  diagnose_limit: 5,
  transcript_after_replays: 2,
  dictation_level: "auto",
  voice_id: null,
};

/** Who is signed in, read from the cache only: it never asks the server. */
export function useCachedMe(): Me | null {
  return useQuery<Me | null>({ queryKey: ME_KEY, queryFn: skipToken }).data ?? null;
}

export function useProfile() {
  const api = useApi();
  const me = useCachedMe();
  return useQuery<Versioned<Profile>>({
    queryKey: PROFILE_KEY,
    queryFn: () => api.getProfile(),
    enabled: me !== null,
    staleTime: 30_000,
  });
}

/** The account values; `data` is undefined while loading or when the call failed. */
export function useAccountSettings() {
  const api = useApi();
  const me = useCachedMe();
  return useQuery<Versioned<AccountSettings>>({
    queryKey: SETTINGS_KEY,
    queryFn: () => api.getSettings(),
    enabled: me !== null,
    staleTime: 5_000,
  });
}

/** The values to show: the account's, or the server defaults while they are not known. */
export function useSettingValues(): AccountSettings {
  return useAccountSettings().data?.data ?? DEFAULT_ACCOUNT_SETTINGS;
}

export interface SaveOptions {
  /** Put the old value back when the save fails. Default true. */
  rollback?: boolean;
  /** Name shown in the failure message. */
  label?: string;
}

/** Saves one change at a time as a PATCH of the changed fields; resolves true when it was saved. */
export function useSaveSettings() {
  const api = useApi();
  const queryClient = useQueryClient();
  const toast = useToast();
  const { setTheme, setFontScale, setShortcuts } = useSettings();

  const apply = useCallback(
    (patch: SettingsInput) => {
      if (patch.theme !== undefined) {
        setTheme(patch.theme, { remember: true, chosen: false });
      }
      if (patch.font_scale !== undefined) {
        setFontScale(patch.font_scale);
      }
      if (patch.shortcuts !== undefined) {
        setShortcuts(patch.shortcuts);
      }
    },
    [setTheme, setFontScale, setShortcuts],
  );

  const mutation = useMutation({
    mutationKey: SAVE_KEY,
    mutationFn: ({ patch }: { patch: SettingsInput; options: SaveOptions }) =>
      api.updateSettings(patch, uuidv7()),
  });

  return useCallback(
    async (patch: SettingsInput, options: SaveOptions = {}): Promise<boolean> => {
      const before = queryClient.getQueryData<Versioned<AccountSettings>>(SETTINGS_KEY);
      const old: Record<string, unknown> = {};
      for (const key of Object.keys(patch)) {
        old[key] = (before?.data as unknown as Record<string, unknown> | undefined)?.[key];
      }
      if (before !== undefined) {
        queryClient.setQueryData<Versioned<AccountSettings>>(SETTINGS_KEY, {
          ...before,
          data: { ...before.data, ...patch },
        });
      }
      apply(patch);
      try {
        const saved = await mutation.mutateAsync({ patch, options });
        if (queryClient.isMutating({ mutationKey: SAVE_KEY }) <= 1) {
          queryClient.setQueryData<Versioned<AccountSettings>>(SETTINGS_KEY, (current) => ({
            data: saved,
            etag: current?.etag ?? null,
          }));
        }
        return true;
      } catch {
        if ((options.rollback ?? true) && before !== undefined) {
          const restore = old as SettingsInput;
          queryClient.setQueryData<Versioned<AccountSettings>>(SETTINGS_KEY, (current) =>
            current === undefined ? before : { ...current, data: { ...current.data, ...restore } },
          );
          apply(restore);
        }
        toast(
          i18n.t("settings:saveFailed", {
            setting:
              options.label ??
              Object.keys(patch)
                .map((field) => i18n.t(`settings:fields.${field}`))
                .join(", "),
          }),
        );
        return false;
      }
    },
    [apply, mutation, queryClient, toast],
  );
}
