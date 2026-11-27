import { QueryClient } from "@tanstack/react-query";
import { render } from "@testing-library/react";

import { App } from "../app/App";
import { createApiClient } from "../api/client";
import { createTestRouter } from "../app/router";
import { deviceStorage, initialLanguage } from "../app/preferences";
import type { FontScale, Theme } from "../app/settings";
import type { Language } from "../i18n/setup";
import { ensureFakeAudio } from "./fake-audio";
import { FakeGateway } from "./fake-gateway";

export interface RenderOptions {
  path?: string;
  gateway?: FakeGateway;
  language?: Language;
  fontScale?: FontScale;
  theme?: Theme;
  router?: ReturnType<typeof createTestRouter>;
}

export function renderApp(options: RenderOptions = {}) {
  ensureFakeAudio();
  const gateway = options.gateway ?? new FakeGateway({ signedIn: true });
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = options.router ?? createTestRouter([options.path ?? "/"]);
  const view = render(
    <App
      router={router}
      queryClient={queryClient}
      language={options.language ?? initialLanguage(deviceStorage(), "en")}
      {...(options.fontScale === undefined ? {} : { fontScale: options.fontScale })}
      {...(options.theme === undefined ? {} : { theme: options.theme })}
      client={(onSessionLost) =>
        createApiClient({
          fetch: gateway.fetch,
          baseUrl: "http://gateway.test",
          appVersion: "0.1.0-test",
          onSessionLost,
        })
      }
    />,
  );
  return { ...view, gateway, router, queryClient };
}
