import { useIsMutating, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

import {
  SAVE_KEY,
  SETTINGS_KEY,
  useAccountSettings,
  useCachedMe,
} from "../features/settings/queries";
import { useSettings } from "./settings";

/**
 * Applies the account's theme, text size and shortcuts to this device and reads them again when the
 * window gets focus or the network returns. Renders nothing. A value the learner is saving right now
 * is never replaced by an older one.
 */
export function AccountSettingsSync() {
  const queryClient = useQueryClient();
  const signedIn = useCachedMe() !== null;
  const settings = useAccountSettings();
  const { theme, setTheme, fontScale, setFontScale, shortcuts, setShortcuts } = useSettings();
  const saving = useIsMutating({ mutationKey: SAVE_KEY }) > 0;
  const account = settings.data?.data;

  useEffect(() => {
    if (account === undefined || saving) {
      return;
    }
    if (account.theme !== theme) {
      setTheme(account.theme, { remember: true, chosen: false });
    }
    if (account.font_scale !== fontScale) {
      setFontScale(account.font_scale);
    }
    if (account.shortcuts !== shortcuts) {
      setShortcuts(account.shortcuts);
    }
  }, [account, saving, theme, fontScale, shortcuts, setTheme, setFontScale, setShortcuts]);

  useEffect(() => {
    if (!signedIn) {
      return undefined;
    }
    const reread = () => {
      if (queryClient.isMutating({ mutationKey: SAVE_KEY }) === 0) {
        void queryClient.invalidateQueries({ queryKey: SETTINGS_KEY, exact: true });
      }
    };
    window.addEventListener("focus", reread);
    window.addEventListener("online", reread);
    return () => {
      window.removeEventListener("focus", reread);
      window.removeEventListener("online", reread);
    };
  }, [signedIn, queryClient]);

  return null;
}
