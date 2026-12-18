import { i18n } from "../../i18n/setup";
import { FakeGateway } from "../../test/fake-gateway";
import { makeExercise, makeLesson, makeToday, makeTopic } from "../../test/fake-grammar";
import { renderApp } from "../../test/render-app";

export const gr = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("en", "grammar")(key, values);
export const grVi = (key: string, values: Record<string, string | number> = {}) =>
  i18n.getFixedT("vi", "grammar")(key, values);

export const signedIn = () => new FakeGateway({ signedIn: true });

export function open(
  path: string,
  gateway: FakeGateway = signedIn(),
  language: "en" | "vi" = "en",
) {
  gateway.me = { ...gateway.me, locale: language };
  return renderApp({ path, gateway, language });
}

export const CODE = "GR-2-04";

/** A gateway whose lesson, session and exercises are ready. */
export function lessonGateway() {
  const gateway = signedIn();
  gateway.grammar.lessons.set(CODE, makeLesson(CODE));
  gateway.grammar.today = { items: [makeToday(CODE), makeToday("GR-2-05")], resume: null };
  return gateway;
}

export { makeExercise, makeLesson, makeToday, makeTopic };
