import { screen } from "@testing-library/react";

import { i18n } from "../i18n/setup";
import { resetOutbox } from "../features/vocab/outbox";
import { installFakeAudio } from "./fake-audio";
import { FakeGateway } from "./fake-gateway";
import { renderApp } from "./render-app";

export const en = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "vocab")(key, values);
export const col = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "collocations")(key, values);
export const game = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "games")(key, values);

export const signedIn = () => new FakeGateway({ signedIn: true });

export function open(path: string, gateway: FakeGateway = signedIn()) {
  resetOutbox();
  return renderApp({ path, gateway });
}

export function freshAudio() {
  return installFakeAudio();
}

export const heading = (name: string | RegExp) => screen.findByRole("heading", { name });

/** Change what the page reports about being visible, and tell it. */
export function setHidden(hidden: boolean): void {
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    get: () => (hidden ? "hidden" : "visible"),
  });
  document.dispatchEvent(new Event("visibilitychange"));
}
