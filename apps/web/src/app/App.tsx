import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { I18nextProvider } from "react-i18next";
import { RouterProvider } from "react-router";
import type { createBrowserRouter } from "react-router";

import { ApiProvider } from "../api/context";
import { createApiClient } from "../api/client";
import type { ApiClient } from "../api/client";
import { markSignedOut } from "../api/session";
import { i18n } from "../i18n/setup";
import type { Language } from "../i18n/setup";
import { APP_VERSION } from "./app-name";
import { AccountPreferencesSync } from "./AccountPreferencesSync";
import { createAppRouter } from "./router";
import { SettingsProvider } from "./settings";
import type { FontScale, Theme } from "./settings";
import { ToastProvider } from "./toast";

type AppRouter = ReturnType<typeof createBrowserRouter>;

export interface AppProps {
  /** Tests pass a memory router and a fake client; the browser build passes nothing. */
  router?: AppRouter;
  client?: (onSessionLost: () => void) => ApiClient;
  queryClient?: QueryClient;
  language?: Language;
  fontScale?: FontScale;
  theme?: Theme;
}

export function App({ router, client, queryClient, language, fontScale, theme }: AppProps) {
  const [state] = useState(() => {
    const queries =
      queryClient ?? new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const onSessionLost = () => {
      markSignedOut(queries);
    };
    const api =
      client?.(onSessionLost) ?? createApiClient({ appVersion: APP_VERSION, onSessionLost });
    return { queries, api, router: router ?? createAppRouter() };
  });
  return (
    <I18nextProvider i18n={i18n}>
      <SettingsProvider
        {...(language === undefined ? {} : { initialLanguage: language })}
        {...(fontScale === undefined ? {} : { initialFontScale: fontScale })}
        {...(theme === undefined ? {} : { initialTheme: theme })}
      >
        <QueryClientProvider client={state.queries}>
          <ApiProvider api={state.api}>
            <ToastProvider>
              <AccountPreferencesSync />
              <RouterProvider router={state.router} />
            </ToastProvider>
          </ApiProvider>
        </QueryClientProvider>
      </SettingsProvider>
    </I18nextProvider>
  );
}
