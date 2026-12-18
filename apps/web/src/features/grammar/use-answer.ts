import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { errorText } from "../../api/error-text";
import { useApi } from "../../api/context";
import type { GrammarAnswerValue, GrammarExercise, GrammarSession } from "../../api/grammar";
import { uuidv7 } from "../../api/uuid";
import { hasCode } from "./query";
import type { SessionCache } from "./use-session-cache";

interface Attempt {
  opId: string;
  key: string;
}

/** Sends one answer at a time for each exercise; a retry of the same answer reuses its ids. */
export function useAnswer(session: GrammarSession, cache: SessionCache) {
  const api = useApi();
  const { t } = useTranslation("grammar");
  const { t: apiText } = useTranslation("api");
  const attempts = useRef(new Map<string, Attempt>());
  const inFlight = useRef(new Set<string>());
  const sent = useRef(new Set<string>());
  const [pending, setPending] = useState<string[]>([]);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [notice, setNotice] = useState<string | null>(null);

  const answer = async (exercise: GrammarExercise, value: GrammarAnswerValue) => {
    const id = exercise.exercise_id;
    if (inFlight.current.has(id) || sent.current.has(id)) {
      return;
    }
    inFlight.current.add(id);
    setPending((now) => [...now, id]);
    setErrors((now) => Object.fromEntries(Object.entries(now).filter(([key]) => key !== id)));
    const attempt = attempts.current.get(id) ?? { opId: uuidv7(), key: uuidv7() };
    attempts.current.set(id, attempt);
    try {
      const result = await api.answerGrammarExercise(
        session.session_id,
        { op_id: attempt.opId, exercise_id: id, value },
        attempt.key,
      );
      attempts.current.delete(id);
      sent.current.add(id);
      cache.withAnswer(result);
    } catch (failure) {
      if (hasCode(failure, "SESSION_FINISHED") || hasCode(failure, "NOT_IN_SESSION")) {
        attempts.current.delete(id);
        setNotice(
          t(hasCode(failure, "SESSION_FINISHED") ? "error.finished" : "error.notInSession"),
        );
        await cache.reload(session.session_id).catch(() => undefined);
      } else {
        setErrors((now) => ({ ...now, [id]: errorText(apiText, failure) }));
      }
    } finally {
      inFlight.current.delete(id);
      setPending((now) => now.filter((item) => item !== id));
    }
  };

  return { answer, pending, errors, notice };
}
