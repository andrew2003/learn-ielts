import { useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";

import { useApi } from "../../api/context";
import type { GrammarAnswer, GrammarSession, GrammarSessionMode } from "../../api/grammar";
import { grammarKeys } from "./query";

/** The open session lives in the query cache; every answer from the server replaces what is held. */
export function useSessionCache(mode: GrammarSessionMode, topicCode: string) {
  const queries = useQueryClient();
  const api = useApi();
  return useMemo(() => {
    const key = grammarKeys.session(mode, topicCode);
    const replace = (session: GrammarSession) => {
      queries.setQueryData(key, session);
    };
    return {
      replace,
      withAnswer: (answer: GrammarAnswer) => {
        queries.setQueryData<GrammarSession>(key, (old) =>
          old === undefined
            ? old
            : {
                ...old,
                answers: [
                  ...old.answers.filter((item) => item.exercise_id !== answer.exercise_id),
                  answer,
                ],
              },
        );
      },
      reload: async (sessionId: string) => {
        const session = await api.getGrammarSession(sessionId);
        replace(session);
        return session;
      },
    };
  }, [queries, api, mode, topicCode]);
}

export type SessionCache = ReturnType<typeof useSessionCache>;
