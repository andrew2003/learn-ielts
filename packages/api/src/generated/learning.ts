/**
 * Generated from the OpenAPI contract by `pnpm api:generate`.
 * Do not edit by hand: change the YAML file and generate again.
 */

export interface paths {
    "/health": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Liveness check; answers without a database or broker. */
        get: operations["learningHealth"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/diagnoses": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * List the wrong questions to diagnose after an attempt.
         * @description F03-R06. Gives the first `limit` wrong questions in the order the learner should look at them, and how many more stay in the error log. Questions already diagnosed stay in the list with state `done` so a learner who left returns to the right one. A record that is not the caller's answers 404, never 403.
         */
        get: operations["listDiagnosisQueue"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/diagnoses/{question_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get what is needed to diagnose one question.
         * @description F03-R06, F03-R22. Gives the evidence, the keywords and the first suggestion (the one known before the replay step: spelling, trap, ask why blank). The evidence is a transcript, so it has the transcript lock of F02-R18: while the learner has an exam open on that section the answer is 409 EXAM_IN_PROGRESS. Practice mode does not lock. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getDiagnosisPrompt"];
        put?: never;
        /**
         * Save the diagnosis of one question.
         * @description F03-R06, F03-R10, F03-R11. Saves the facts and the cause the learner chose. The server computes `system_cause` itself and keeps it next to `final_cause`. The same `op_id` again answers 200 with the stored body and `Idempotent-Replayed: true`. The same `Idempotency-Key` with another body answers 422 with code IDEMPOTENCY_MISMATCH. A record that is not the caller's answers 404, never 403.
         */
        post: operations["saveDiagnosis"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/diagnoses/{question_id}/suggestion": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ask the suggested cause for the facts so far; nothing is saved.
         * @description F03-R22 steps 4 to 6. The cause the machine suggests depends on the replay, the keyword answers and the second answer, which all exist before the save. It is a POST only because the facts are a body; it stores nothing. Same lock as `getDiagnosisPrompt`. A record that is not the caller's answers 404, never 403.
         */
        post: operations["suggestDiagnosisCause"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/listening/dictations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Save one dictated sentence and get the next level.
         * @description F03-R19, F03-R21. Saves the score of one sentence and says whether the next level goes up, down or stays. The same `op_id` again counts once. A record that is not the caller's answers 404, never 403.
         */
        post: operations["saveDictation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/listening/level": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get the learner's Listening level.
         * @description F10-R01, F03-R04. A learner who has not placed or skipped is at level 1 with reason DEFAULT_LEVEL. Level 1 to 4 is the `level` of the AI lessons. `open_part` is 1 in this version.
         */
        get: operations["getListeningLevel"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/listening/placement": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Place the learner's Listening level, or skip placing.
         * @description F10-R01. Send `{skip: true}` for level 1 (reason SKIPPED), or the three self-check answers (step 1 slow everyday talk, step 2 normal-speed talk of two people, step 3 a short talk or lecture; each yes, partly or no). The level is 1 plus the number of `yes` answers counted from step 1 until the first answer that is not `yes`. A new call replaces the old one. The answers themselves are not stored.
         */
        post: operations["placeListeningLevel"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/listening/suggested": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get suggested AI lessons of the learner's level.
         * @description F03-R04. Only AI lessons of the learner's level; the learner's own tests are not in this list (the web shows them from the library first). A lesson with `audio` missing has no audio yet. When there are too few lessons of the level the service asks for one to be written and answers `composing` true; that request is limited per learner and per day, and a failed one waits an hour. Answers `Cache-Control: private, no-store`.
         */
        get: operations["getListeningSuggested"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/listening/sections/{section_id}/transcript": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get the transcript and short-lived audio links of a section.
         * @description F03-R03, F02-R18. Answers `Cache-Control: private, no-store`. While the learner has an exam open on the section: 409 EXAM_IN_PROGRESS. A section without a transcript: 404 NO_TRANSCRIPT (the web turns the per-sentence tools off). A record that is not the caller's answers 404, never 403.
         */
        get: operations["getSectionTranscript"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/listening/sections/{section_id}/translations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Translate or explain up to 20 transcript sentences.
         * @description F03-R02, F03-R20, F10-R11. `lang` is `vi` (default), `en` or `both`: `vi` is a Vietnamese translation with a short note for an idiom, `en` a plain-English restatement with a gloss of a hard word. While the learner has an exam open on the section: 409 EXAM_IN_PROGRESS, the stored translations are not read either. A sentence id that is not in the section: 422, field `sentence_ids`, code UNKNOWN_SENTENCE. A translation is stored per learner and per sentence text, so an edited sentence is translated again. The call waits for the job a few seconds; when it is not done the answer is `202 {state: pending}` with `Retry-After` and the same call again finds the work. The language preference is not stored on the server: the web sends `lang`. Always `Cache-Control: private, no-store`. A record that is not the caller's answers 404, never 403.
         */
        post: operations["translateSectionSentences"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/activity": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Send minutes of study in a batch.
         * @description F12-R02. One to 100 rows. The answer is 200 with a list per row (`applied`, `duplicates`, `rejected`): one wrong row never makes the others fail, so a phone that was offline for days loses nothing. A row code is FUTURE_TIME or INVALID_RANGE. `user_id` is never taken from the body.
         */
        post: operations["recordActivity"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/error-patterns": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * List the error patterns of the learner.
         * @description F09-R01, F09-R02. `tab=to_fix` is the short list (the web sends the learner's own number as `limit`, default 3 for this tab), `all` lists everything, `fixed` the ones the learner closed. Newest first within the same priority.
         */
        get: operations["listErrorPatterns"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/error-patterns/{pattern_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get one pattern and its errors, newest first.
         * @description F09-R04. `answers_locked` is true on an instance while an exam is open on its section; `given` and `correct` are then left out (F02-R18). A record that is not the caller's answers 404, never 403.
         */
        get: operations["getErrorPattern"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/error-patterns/{pattern_id}/status": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Mark a pattern fixed or reopen it.
         * @description F09-R03. Only the learner closes a pattern; the server never does it by itself. A record that is not the caller's answers 404, never 403.
         */
        post: operations["setErrorPatternStatus"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/errors/{error_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Change the cause or the code of one error.
         * @description F09-R06. Sets `cause_by` to `user`; the learner's edit always wins over the machine's. An empty body, a cause that is not in the list of the skill (INVALID_CAUSE) or a code that is not in the list (INVALID_CODE) answers 422. A record that is not the caller's answers 404, never 403.
         */
        patch: operations["updateError"];
        trace?: never;
    };
    "/api/v1/errors/{error_id}/dispute": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Say the machine's marking of this error is wrong.
         * @description F09-R05. The error leaves the statistics and the patterns. Repeating the call answers 200 with the same state. A record that is not the caller's answers 404, never 403.
         */
        post: operations["disputeError"];
        /**
         * Take the dispute back.
         * @description F09-R05. The error counts again. Repeating the call answers 200 with the same state. A record that is not the caller's answers 404, never 403.
         */
        delete: operations["withdrawErrorDispute"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/errors/stats": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get error rates for a period.
         * @description F09-R07, F09-R12. Counts only what the learner answered; disputed and other excluded errors are left out. `rate_per_100` is null when nothing was answered. `enough_data` false means the web says there is not enough data.
         */
        get: operations["getErrorStats"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        /** @description Error body, served as application/problem+json. */
        Problem: {
            type: string;
            title: string;
            status: number;
            /** @description Fixed upper-case code; the app shows its own text for it. */
            code: string;
            detail?: string;
            trace_id: string;
            errors?: {
                field: string;
                code: string;
            }[];
        };
        /** @enum {string} */
        Skill: "listening" | "reading" | "writing" | "speaking";
        /** @enum {string} */
        AttemptMode: "exam" | "practice";
        /** @description A cause of the list of the skill (`common::taxonomy`, version 1). Open string: the client shows `Other` for a value it does not know. A cause that is not in the list of the skill is refused with 422 and the field error INVALID_CAUSE. */
        CauseCode: string;
        /** @description A grammar error code such as `ART-01`. Open string; the client shows `Other` for an unknown value. */
        ErrorCode: string;
        /** @description The code of an error pattern: an upper-case question type slug for Listening and Reading (for example `FORM_COMPLETION`), or a grammar code `ABC-NN` once one exists. Open string; the client shows `Other` for an unknown value. */
        PatternCode: string;
        /** @description Lower-case slug of a question type. Open string; the client shows `Other` for an unknown value. */
        QuestionTypeSlug: string;
        /** @enum {string} */
        Confidence: "high" | "medium";
        /**
         * @description Who set the cause. A cause set by the learner always wins over the other two.
         * @enum {string}
         */
        CauseSource: "system" | "ai" | "user";
        /** @description One wrong question to diagnose. `pair_question_id` is the other question of an either-order pair, which is diagnosed once. */
        DiagnosisQueueItem: {
            /** Format: uuid */
            question_id: string;
            number: number;
            part?: number | null;
            question_type?: components["schemas"]["QuestionTypeSlug"] | null;
            /** @enum {string} */
            state: "pending" | "done";
            reasons: ("REPEATED_PATTERN" | "RELAPSED" | "FIRST_TIME")[];
            pair_question_id?: string | null;
        };
        DiagnosisQueue: {
            limit: number;
            queue: components["schemas"]["DiagnosisQueueItem"][];
            /** @description Wrong questions that are not in `queue`; they stay in the error log (F03-R06). */
            remaining: number;
        };
        /** @description The transcript sentence that holds the answer. `start_ms` and `end_ms` come together or not at all; times are on the play timeline. */
        Evidence: {
            sentence_id?: string | null;
            part: number;
            text: string;
            start_ms?: number;
            end_ms?: number;
        };
        Keyword: {
            word: string;
            start_ms?: number;
            end_ms?: number;
        };
        KeywordCheck: {
            word: string;
            known: boolean | null;
        };
        /** @description What the machine suggests. `excluded` set means the answer is not an error (F03-R10, F09-R05): the web does not ask for a cause. */
        CauseSuggestion: {
            suggestion: {
                cause: components["schemas"]["CauseCode"];
                confidence: components["schemas"]["Confidence"];
                /**
                 * @description Upper-case key the web translates.
                 * @enum {string}
                 */
                why: "NEAR_MISS_SPELLING" | "SUFFIX_ONLY" | "TRAP_PASSAGE" | "KEYWORD_UNKNOWN" | "REPLAYED_STILL_WRONG" | "CORRECT_AFTER_REPLAY" | "BLANK_NOT_IN_TIME";
            } | null;
            ask_blank_reason: boolean;
            excluded: ("GUESSED" | "INTERRUPTED_BLANK") | null;
        };
        /** @enum {string} */
        BlankReason: "NOT_IN_TIME" | "DID_NOT_KNOW";
        /** @description What the learner did while diagnosing one question. The server computes the suggested cause from it (F03-R22 steps 4 to 6). */
        DiagnosisFacts: {
            /** @description The answer given again after listening. */
            user_answer?: string | string[] | null;
            replays: number;
            speed: number;
            keyword_checks: components["schemas"]["KeywordCheck"][];
            blank_reason?: components["schemas"]["BlankReason"] | null;
            guessed: boolean;
        };
        /** @description The facts plus the cause the learner chose. It never carries `system_cause`: the server computes it, so the rate of accepted suggestions can be measured (F03-R11). */
        SaveDiagnosisRequest: {
            /** @description The answer given again after listening. */
            user_answer?: string | string[] | null;
            replays: number;
            speed: number;
            keyword_checks: components["schemas"]["KeywordCheck"][];
            blank_reason?: components["schemas"]["BlankReason"] | null;
            guessed: boolean;
            /** Format: uuid */
            op_id: string;
            transcript_shown_after?: number | null;
            final_cause: components["schemas"]["CauseCode"];
            fix?: {
                /** @enum {string} */
                kind: "dictation" | "shadowing" | "drill" | "none";
                /** @enum {string} */
                state: "later" | "now" | "done";
            } | null;
            duration_ms: number;
        };
        /** @description A saved diagnosis. `final_cause` always wins; `system_cause` is kept next to it (F03-R11). The stored body does not return `op_id`. */
        Diagnosis: {
            /** @description The answer given again after listening. */
            user_answer?: string | string[] | null;
            replays?: number;
            speed?: number;
            keyword_checks?: components["schemas"]["KeywordCheck"][];
            blank_reason?: components["schemas"]["BlankReason"] | null;
            guessed?: boolean;
            /** Format: uuid */
            op_id?: string;
            transcript_shown_after?: number | null;
            final_cause: components["schemas"]["CauseCode"];
            fix?: {
                /** @enum {string} */
                kind: "dictation" | "shadowing" | "drill" | "none";
                /** @enum {string} */
                state: "later" | "now" | "done";
            } | null;
            duration_ms?: number;
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            attempt_id: string;
            question_ids: string[];
            system_cause: components["schemas"]["CauseCode"] | null;
            /** Format: date-time */
            created_at: string;
        };
        /** @description What the web needs to diagnose one question. `evidence` is absent when `has_evidence` is false: the replay step is skipped and the learner chooses. */
        DiagnosisPrompt: {
            /** Format: uuid */
            question_id: string;
            number: number;
            part?: number | null;
            question_type?: components["schemas"]["QuestionTypeSlug"] | null;
            pair_question_ids: string[];
            has_evidence: boolean;
            evidence?: components["schemas"]["Evidence"];
            keywords: components["schemas"]["Keyword"][];
            first_suggestion: components["schemas"]["CauseSuggestion"];
            saved?: components["schemas"]["Diagnosis"];
        };
        /** @enum {string} */
        DictationLevel: "words" | "half" | "full";
        /** @description The five outcomes of F03-R21. */
        DictationScore: {
            total: number;
            correct: number;
            missing: number;
            extra: number;
            misspelled: number;
            wrong_form: number;
            ratio: number;
        };
        SaveDictationRequest: {
            /** Format: uuid */
            op_id: string;
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            sentence_id: string;
            level: components["schemas"]["DictationLevel"];
            input: string;
            score: components["schemas"]["DictationScore"];
            hints_used: number;
            duration_ms: number;
        };
        DictationSaved: {
            next_level: components["schemas"]["DictationLevel"];
            /** @enum {string} */
            change: "raise" | "lower" | "keep";
        };
        ListeningLevel: {
            level: number;
            /** @description The highest part the learner may open. Always 1 in this version. */
            open_part: number;
            /** @enum {string} */
            reason: "DEFAULT_LEVEL" | "PLACED" | "SKIPPED";
            /** Format: date-time */
            placed_at: string | null;
        };
        /** @description Exactly one of `skip` or `answers`. */
        PlaceListeningLevelRequest: {
            /** @enum {boolean} */
            skip?: true;
            /** @description The three steps, each once. */
            answers?: {
                /** @enum {integer} */
                step: 1 | 2 | 3;
                /** @enum {string} */
                result: "yes" | "partly" | "no";
            }[];
        };
        SuggestedLesson: {
            /** Format: uuid */
            test_id: string;
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            version_id: string;
            title: string;
            /** @enum {string} */
            source: "ai_made";
            level: number;
            topic: string | null;
            accent: string | null;
            /**
             * @description `missing` means the audio is being prepared.
             * @enum {string}
             */
            audio: "ready" | "missing";
            /** Format: date-time */
            created_at: string;
        };
        ListeningSuggested: {
            level: number;
            items: components["schemas"]["SuggestedLesson"][];
            /** @description True while a lesson is being written for this learner. */
            composing: boolean;
        };
        TranscriptWord: {
            text: string;
            start_ms: number;
            end_ms: number;
            low_confidence: boolean;
        };
        TranslateSentencesRequest: {
            sentence_ids: string[];
            /**
             * @default vi
             * @enum {string}
             */
            lang: "vi" | "en" | "both";
        };
        SentenceTranslation: {
            /** Format: uuid */
            sentence_id: string;
            /** @description Only when `vi` or `both` was asked. */
            vi?: string;
            /** @description Only when `en` or `both` was asked. */
            en?: string;
        };
        SentenceTranslations: {
            /** @enum {string} */
            lang: "vi" | "en" | "both";
            /** @description In the order of the request, only the asked language fields. */
            items: components["schemas"]["SentenceTranslation"][];
            /** @description Sentences the model did not answer; the web shows "try again". */
            unavailable: string[];
        };
        TranslationPending: {
            /** @enum {string} */
            state: "pending";
        };
        TranscriptSentence: {
            /** Format: uuid */
            id: string;
            part: number;
            index: number;
            text: string;
            speaker: string | null;
            start_ms: number;
            end_ms: number;
            question_numbers: number[];
            words?: components["schemas"]["TranscriptWord"][];
            translation?: {
                vi?: string;
                en?: string;
            };
        };
        /** @description Times are on the play timeline. `url` is short-lived and only given to someone who may read the section. */
        SectionTranscript: {
            /** Format: uuid */
            section_id: string;
            audio: {
                part: number;
                /** Format: uri */
                url: string;
                /** Format: date-time */
                expires_at: string;
                duration_ms: number;
            }[];
            sentences: components["schemas"]["TranscriptSentence"][];
        };
        ActivityItem: {
            /** Format: uuid */
            op_id: string;
            device: string;
            /** Format: date-time */
            from: string;
            /** Format: date-time */
            to: string;
            /** @description Known: listening_session, dictation, shadowing, diagnosis, practice, exam, reading, writing, speaking, vocab, grammar. */
            kind: string;
            ref?: {
                type: string;
                /** Format: uuid */
                id: string;
            };
        };
        ActivityBatch: {
            items: components["schemas"]["ActivityItem"][];
        };
        /** @description One answer per row: a wrong row never makes the others fail. */
        ActivityResult: {
            applied: string[];
            duplicates: string[];
            rejected: {
                /** Format: uuid */
                op_id: string;
                /** @enum {string} */
                code: "FUTURE_TIME" | "INVALID_RANGE";
            }[];
        };
        ErrorPatternSummary: {
            /** Format: uuid */
            id: string;
            skill: components["schemas"]["Skill"];
            code: components["schemas"]["PatternCode"];
            cause: components["schemas"]["CauseCode"];
            count_7d: number;
            /** @description Opaque: higher comes first, never shown as a number. */
            priority: number;
            reasons: ("REPEATED" | "RELAPSED" | "WEAKEST_SKILL" | "RECENT")[];
            /** @enum {string} */
            status: "new" | "fixing" | "stable" | "fixed" | "relapsed";
            /** @description Only a soft strip: nothing becomes `fixed` by itself (F09-R03). */
            suggest_fixed: boolean;
            /** Format: date-time */
            last_seen_at: string;
        };
        ErrorInstance: {
            /** Format: uuid */
            id: string;
            pattern_id: string | null;
            skill: components["schemas"]["Skill"];
            /** Format: uuid */
            attempt_id: string;
            /** Format: uuid */
            question_id: string;
            question_number: number;
            part: number | null;
            /** Format: uuid */
            section_id: string;
            question_type: components["schemas"]["QuestionTypeSlug"] | null;
            mode: components["schemas"]["AttemptMode"];
            cause: components["schemas"]["CauseCode"] | null;
            suggested_cause: components["schemas"]["CauseCode"] | null;
            cause_by: components["schemas"]["CauseSource"];
            code: components["schemas"]["ErrorCode"] | null;
            excluded_reason: ("DISPUTED" | "AI_UNREVIEWED" | "POOR_AUDIO" | "REPORTED_WRONG" | "INTERRUPTED_BLANK" | "GUESSED") | null;
            disputed: boolean;
            removed_reason: "REGRADED_CORRECT" | null;
            /** Format: date-time */
            occurred_at: string;
            /** @description True while an exam is open on that section; `given` and `correct` are then absent. */
            answers_locked: boolean;
            given?: string | string[];
            correct?: string[];
        };
        ErrorPatternList: {
            items: components["schemas"]["ErrorPatternSummary"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        /** @description Newest instance first. */
        ErrorPatternDetail: {
            pattern: components["schemas"]["ErrorPatternSummary"];
            items: components["schemas"]["ErrorInstance"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        SetErrorPatternStatusRequest: {
            /** @enum {string} */
            status: "fixed" | "reopen";
        };
        /** @description At least one field. Sets `cause_by` to `user`. */
        UpdateErrorRequest: {
            cause?: components["schemas"]["CauseCode"];
            code?: components["schemas"]["ErrorCode"];
        };
        /** @description Disputed and the other excluded errors (F09-R05) are not counted. */
        ErrorStats: {
            /** @enum {string} */
            range: "7d" | "30d" | "90d";
            /** @enum {string} */
            mode: "exam" | "practice" | "all";
            /** Format: date-time */
            from: string;
            /** Format: date-time */
            to: string;
            /** @description False means the web writes "not enough data" instead of the rates (F09-R12). */
            enough_data: boolean;
            min_answers: number;
            totals: {
                answered: number;
                wrong: number;
                /** @description Wrong answers per 100 answered; null when nothing was answered (never a division by zero). */
                rate_per_100: number | null;
            };
            previous: {
                answered: number;
                wrong: number;
                /** @description Wrong answers per 100 answered; null when nothing was answered (never a division by zero). */
                rate_per_100: number | null;
            } | null;
            by_skill: {
                skill: components["schemas"]["Skill"];
                answered: number;
                wrong: number;
                /** @description Wrong answers per 100 answered; null when nothing was answered (never a division by zero). */
                rate_per_100: number | null;
            }[];
            by_cause: {
                cause: components["schemas"]["CauseCode"];
                count: number;
                share: number;
            }[];
            /** @description Errors of the causes that are not in the top 5. */
            other_count: number;
            by_question_type: {
                question_type: components["schemas"]["QuestionTypeSlug"];
                answered: number;
                wrong: number;
                /** @description Wrong answers per 100 answered; null when nothing was answered (never a division by zero). */
                rate_per_100: number | null;
            }[];
            timeline: {
                /** @description Day in the learner's time zone. */
                date: string;
                answered: number;
                wrong: number;
            }[];
        };
    };
    responses: {
        /** @description The request is malformed (code BAD_REQUEST). */
        BadRequest: {
            headers: {
                [name: string]: unknown;
            };
            content: {
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
        /** @description No valid session (code UNAUTHENTICATED). */
        Unauthorized: {
            headers: {
                [name: string]: unknown;
            };
            content: {
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
        /** @description The record does not exist or is not the caller's (code NOT_FOUND). */
        NotFound: {
            headers: {
                [name: string]: unknown;
            };
            content: {
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
        /** @description A field is invalid; errors[] lists each field and code (code VALIDATION_FAILED). */
        Unprocessable: {
            headers: {
                [name: string]: unknown;
            };
            content: {
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
        /** @description Too many requests; see the Retry-After header (code RATE_LIMITED). */
        TooManyRequests: {
            headers: {
                [name: string]: unknown;
            };
            content: {
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
        /** @description Unexpected failure (code INTERNAL). */
        InternalError: {
            headers: {
                [name: string]: unknown;
            };
            content: {
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
        /** @description The service cannot answer now (code UNAVAILABLE). */
        ServiceUnavailable: {
            headers: {
                [name: string]: unknown;
            };
            content: {
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
    };
    parameters: {
        /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
        IdempotencyKey: string;
        /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
        WebRequest: "ielts-web";
        /** @description The attempt. */
        AttemptId: string;
        /** @description The question. */
        QuestionId: string;
        /** @description The section. */
        SectionId: string;
        /** @description The error pattern. */
        PatternId: string;
        /** @description The error. */
        ErrorId: string;
        /** @description Page size. */
        Limit: number;
        /** @description Opaque cursor of the previous page (`next_cursor`). */
        Cursor: string;
        /** @description How many wrong questions to list. */
        DiagnosisLimit: number;
        /** @description Which list. */
        PatternTab: "to_fix" | "all" | "fixed";
        /** @description Only this skill. */
        SkillFilter: components["schemas"]["Skill"];
        /** @description Period ending now. */
        StatsRange: "7d" | "30d" | "90d";
        /** @description Which attempts to count. */
        StatsMode: "exam" | "practice" | "all";
    };
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    learningHealth: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The service is running. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": {
                        /** @enum {string} */
                        status: "ok";
                    };
                };
            };
        };
    };
    listDiagnosisQueue: {
        parameters: {
            query?: {
                /** @description How many wrong questions to list. */
                limit?: components["parameters"]["DiagnosisLimit"];
            };
            header?: never;
            path: {
                /** @description The attempt. */
                attempt_id: components["parameters"]["AttemptId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "limit": 5,
                     *       "queue": [
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
                     *           "number": 3,
                     *           "part": 1,
                     *           "question_type": "form_completion",
                     *           "state": "pending",
                     *           "reasons": [
                     *             "REPEATED_PATTERN"
                     *           ],
                     *           "pair_question_id": null
                     *         },
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0202",
                     *           "number": 7,
                     *           "part": 1,
                     *           "question_type": "form_completion",
                     *           "state": "done",
                     *           "reasons": [
                     *             "FIRST_TIME"
                     *           ],
                     *           "pair_question_id": null
                     *         }
                     *       ],
                     *       "remaining": 2
                     *     }
                     */
                    "application/json": components["schemas"]["DiagnosisQueue"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes NOT_GRADED). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getDiagnosisPrompt: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The attempt. */
                attempt_id: components["parameters"]["AttemptId"];
                /** @description The question. */
                question_id: components["parameters"]["QuestionId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
                     *       "number": 3,
                     *       "part": 1,
                     *       "question_type": "form_completion",
                     *       "pair_question_ids": [],
                     *       "has_evidence": true,
                     *       "evidence": {
                     *         "sentence_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0401",
                     *         "part": 1,
                     *         "text": "The library opens at nine on weekdays.",
                     *         "start_ms": 12400,
                     *         "end_ms": 15100
                     *       },
                     *       "keywords": [
                     *         {
                     *           "word": "library",
                     *           "start_ms": 12400,
                     *           "end_ms": 12900
                     *         }
                     *       ],
                     *       "first_suggestion": {
                     *         "suggestion": {
                     *           "cause": "SPELLING",
                     *           "confidence": "medium",
                     *           "why": "NEAR_MISS_SPELLING"
                     *         },
                     *         "ask_blank_reason": false,
                     *         "excluded": null
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["DiagnosisPrompt"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes NOT_GRADED, EXAM_IN_PROGRESS). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The question was answered right, so there is nothing to diagnose (code VALIDATION_FAILED, field error NOT_A_WRONG_ANSWER). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    saveDiagnosis: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt. */
                attempt_id: components["parameters"]["AttemptId"];
                /** @description The question. */
                question_id: components["parameters"]["QuestionId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0701",
                 *       "user_answer": "nine",
                 *       "replays": 2,
                 *       "speed": 1,
                 *       "keyword_checks": [
                 *         {
                 *           "word": "library",
                 *           "known": true
                 *         }
                 *       ],
                 *       "blank_reason": null,
                 *       "guessed": false,
                 *       "transcript_shown_after": 2,
                 *       "final_cause": "NOT_HEARD",
                 *       "fix": {
                 *         "kind": "dictation",
                 *         "state": "later"
                 *       },
                 *       "duration_ms": 41000
                 *     }
                 */
                "application/json": components["schemas"]["SaveDiagnosisRequest"];
            };
        };
        responses: {
            /** @description Already saved with this `op_id`; the stored body is returned. */
            200: {
                headers: {
                    /** @description `true` when this is the stored answer of an earlier call with the same op_id. */
                    "Idempotent-Replayed"?: "true";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "user_answer": "nine",
                     *       "replays": 2,
                     *       "speed": 1,
                     *       "keyword_checks": [
                     *         {
                     *           "word": "library",
                     *           "known": true
                     *         }
                     *       ],
                     *       "blank_reason": null,
                     *       "guessed": false,
                     *       "transcript_shown_after": 2,
                     *       "final_cause": "NOT_HEARD",
                     *       "fix": {
                     *         "kind": "dictation",
                     *         "state": "later"
                     *       },
                     *       "duration_ms": 41000,
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0801",
                     *       "attempt_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0101",
                     *       "question_ids": [
                     *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201"
                     *       ],
                     *       "system_cause": "SPELLING",
                     *       "created_at": "2026-12-14T09:30:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Diagnosis"];
                };
            };
            /** @description The diagnosis was saved. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "user_answer": "nine",
                     *       "replays": 2,
                     *       "speed": 1,
                     *       "keyword_checks": [
                     *         {
                     *           "word": "library",
                     *           "known": true
                     *         }
                     *       ],
                     *       "blank_reason": null,
                     *       "guessed": false,
                     *       "transcript_shown_after": 2,
                     *       "final_cause": "NOT_HEARD",
                     *       "fix": {
                     *         "kind": "dictation",
                     *         "state": "later"
                     *       },
                     *       "duration_ms": 41000,
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0801",
                     *       "attempt_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0101",
                     *       "question_ids": [
                     *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201"
                     *       ],
                     *       "system_cause": "SPELLING",
                     *       "created_at": "2026-12-14T09:30:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Diagnosis"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes NOT_GRADED, EXAM_IN_PROGRESS). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid (code VALIDATION_FAILED) or the key was used with another body (code IDEMPOTENCY_MISMATCH). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    suggestDiagnosisCause: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt. */
                attempt_id: components["parameters"]["AttemptId"];
                /** @description The question. */
                question_id: components["parameters"]["QuestionId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "user_answer": "nine",
                 *       "replays": 2,
                 *       "speed": 1,
                 *       "keyword_checks": [
                 *         {
                 *           "word": "library",
                 *           "known": true
                 *         }
                 *       ],
                 *       "blank_reason": null,
                 *       "guessed": false
                 *     }
                 */
                "application/json": components["schemas"]["DiagnosisFacts"];
            };
        };
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "suggestion": {
                     *         "cause": "SPELLING",
                     *         "confidence": "medium",
                     *         "why": "NEAR_MISS_SPELLING"
                     *       },
                     *       "ask_blank_reason": false,
                     *       "excluded": null
                     *     }
                     */
                    "application/json": components["schemas"]["CauseSuggestion"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes NOT_GRADED, EXAM_IN_PROGRESS). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The question was answered right, so there is nothing to diagnose (code VALIDATION_FAILED, field error NOT_A_WRONG_ANSWER). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    saveDictation: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0701",
                 *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                 *       "sentence_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0401",
                 *       "level": "words",
                 *       "input": "the library opens at nine on weekdays",
                 *       "score": {
                 *         "total": 7,
                 *         "correct": 6,
                 *         "missing": 0,
                 *         "extra": 0,
                 *         "misspelled": 1,
                 *         "wrong_form": 0,
                 *         "ratio": 0.86
                 *       },
                 *       "hints_used": 1,
                 *       "duration_ms": 52000
                 *     }
                 */
                "application/json": components["schemas"]["SaveDictationRequest"];
            };
        };
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "next_level": "half",
                     *       "change": "raise"
                     *     }
                     */
                    "application/json": components["schemas"]["DictationSaved"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getListeningLevel: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "level": 1,
                     *       "open_part": 1,
                     *       "reason": "DEFAULT_LEVEL",
                     *       "placed_at": null
                     *     }
                     */
                    "application/json": components["schemas"]["ListeningLevel"];
                };
            };
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    placeListeningLevel: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "answers": [
                 *         {
                 *           "step": 1,
                 *           "result": "yes"
                 *         },
                 *         {
                 *           "step": 2,
                 *           "result": "yes"
                 *         },
                 *         {
                 *           "step": 3,
                 *           "result": "partly"
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["PlaceListeningLevelRequest"];
            };
        };
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "level": 3,
                     *       "open_part": 1,
                     *       "reason": "PLACED",
                     *       "placed_at": "2026-12-14T09:30:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["ListeningLevel"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getListeningSuggested: {
        parameters: {
            query?: {
                /** @description How many lessons at most. */
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "level": 2,
                     *       "items": [
                     *         {
                     *           "test_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0801",
                     *           "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *           "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0802",
                     *           "title": "Booking a room",
                     *           "source": "ai_made",
                     *           "level": 2,
                     *           "topic": "education",
                     *           "accent": "british",
                     *           "audio": "missing",
                     *           "created_at": "2026-12-14T09:30:00Z"
                     *         }
                     *       ],
                     *       "composing": false
                     *     }
                     */
                    "application/json": components["schemas"]["ListeningSuggested"];
                };
            };
            401: components["responses"]["Unauthorized"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            /** @description Content cannot answer now (code UNAVAILABLE); try again after `Retry-After` seconds. */
            503: {
                headers: {
                    /** @description Seconds to wait. */
                    "Retry-After"?: number;
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
        };
    };
    getSectionTranscript: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The section. */
                section_id: components["parameters"]["SectionId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    /** @description Always `private, no-store`. */
                    "Cache-Control"?: "private, no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *       "audio": [
                     *         {
                     *           "part": 1,
                     *           "url": "https://media.example.test/audio/part1.mp3?sig=abc",
                     *           "expires_at": "2026-12-14T09:30:00Z",
                     *           "duration_ms": 480000
                     *         }
                     *       ],
                     *       "sentences": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0401",
                     *           "part": 1,
                     *           "index": 0,
                     *           "text": "The library opens at nine on weekdays.",
                     *           "speaker": null,
                     *           "start_ms": 12400,
                     *           "end_ms": 15100,
                     *           "question_numbers": [
                     *             3
                     *           ],
                     *           "words": [
                     *             {
                     *               "text": "The",
                     *               "start_ms": 12400,
                     *               "end_ms": 12550,
                     *               "low_confidence": false
                     *             }
                     *           ],
                     *           "translation": {
                     *             "en": "The library opens at nine on weekdays."
                     *           }
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SectionTranscript"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The section is not the caller's (code NOT_FOUND) or has no transcript (code NO_TRANSCRIPT). */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    translateSectionSentences: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The section. */
                section_id: components["parameters"]["SectionId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "sentence_ids": [
                 *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0401"
                 *       ],
                 *       "lang": "vi"
                 *     }
                 */
                "application/json": components["schemas"]["TranslateSentencesRequest"];
            };
        };
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    /** @description Always `private, no-store`. */
                    "Cache-Control"?: "private, no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "lang": "both",
                     *       "items": [
                     *         {
                     *           "sentence_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0401",
                     *           "vi": "(a Vietnamese translation of the sentence)",
                     *           "en": "The library starts its day at nine o'clock from Monday to Friday."
                     *         }
                     *       ],
                     *       "unavailable": []
                     *     }
                     */
                    "application/json": components["schemas"]["SentenceTranslations"];
                };
            };
            /** @description The translation is not ready yet; ask again after `Retry-After` seconds. */
            202: {
                headers: {
                    /** @description Seconds to wait. */
                    "Retry-After"?: number;
                    /** @description Always `private, no-store`. */
                    "Cache-Control"?: "private, no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "state": "pending"
                     *     }
                     */
                    "application/json": components["schemas"]["TranslationPending"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The section is not the caller's (code NOT_FOUND) or has no transcript (code NO_TRANSCRIPT). */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS, IDEMPOTENCY_MISMATCH). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid; errors[] lists each field and code (code VALIDATION_FAILED). A sentence that is not in the section is field `sentence_ids`, code UNKNOWN_SENTENCE. */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    recordActivity: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "items": [
                 *         {
                 *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0701",
                 *           "device": "web-3f9a",
                 *           "from": "2026-12-14T09:00:00Z",
                 *           "to": "2026-12-14T09:20:00Z",
                 *           "kind": "listening_session",
                 *           "ref": {
                 *             "type": "section",
                 *             "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301"
                 *           }
                 *         },
                 *         {
                 *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0702",
                 *           "device": "web-3f9a",
                 *           "from": "2027-12-14T09:00:00Z",
                 *           "to": "2027-12-14T09:20:00Z",
                 *           "kind": "dictation"
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["ActivityBatch"];
            };
        };
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "applied": [
                     *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0701"
                     *       ],
                     *       "duplicates": [],
                     *       "rejected": [
                     *         {
                     *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0702",
                     *           "code": "FUTURE_TIME"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["ActivityResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listErrorPatterns: {
        parameters: {
            query?: {
                /** @description Which list. */
                tab?: components["parameters"]["PatternTab"];
                /** @description Only this skill. */
                skill?: components["parameters"]["SkillFilter"];
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description Opaque cursor of the previous page (`next_cursor`). */
                cursor?: components["parameters"]["Cursor"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0501",
                     *           "skill": "listening",
                     *           "code": "FORM_COMPLETION",
                     *           "cause": "SPELLING",
                     *           "count_7d": 4,
                     *           "priority": 820,
                     *           "reasons": [
                     *             "REPEATED",
                     *             "RECENT"
                     *           ],
                     *           "status": "fixing",
                     *           "suggest_fixed": false,
                     *           "last_seen_at": "2026-12-14T09:30:00Z"
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["ErrorPatternList"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getErrorPattern: {
        parameters: {
            query?: {
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description Opaque cursor of the previous page (`next_cursor`). */
                cursor?: components["parameters"]["Cursor"];
            };
            header?: never;
            path: {
                /** @description The error pattern. */
                pattern_id: components["parameters"]["PatternId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "pattern": {
                     *         "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0501",
                     *         "skill": "listening",
                     *         "code": "FORM_COMPLETION",
                     *         "cause": "SPELLING",
                     *         "count_7d": 4,
                     *         "priority": 820,
                     *         "reasons": [
                     *           "REPEATED",
                     *           "RECENT"
                     *         ],
                     *         "status": "fixing",
                     *         "suggest_fixed": false,
                     *         "last_seen_at": "2026-12-14T09:30:00Z"
                     *       },
                     *       "items": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0601",
                     *           "pattern_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0501",
                     *           "skill": "listening",
                     *           "attempt_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0101",
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
                     *           "question_number": 3,
                     *           "part": 1,
                     *           "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *           "question_type": "form_completion",
                     *           "mode": "practice",
                     *           "cause": "SPELLING",
                     *           "suggested_cause": "SPELLING",
                     *           "cause_by": "system",
                     *           "code": null,
                     *           "excluded_reason": null,
                     *           "disputed": false,
                     *           "removed_reason": null,
                     *           "occurred_at": "2026-12-14T09:30:00Z",
                     *           "answers_locked": false,
                     *           "given": "ten",
                     *           "correct": [
                     *             "nine"
                     *           ]
                     *         },
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0602",
                     *           "pattern_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0501",
                     *           "skill": "listening",
                     *           "attempt_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0101",
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
                     *           "question_number": 3,
                     *           "part": 1,
                     *           "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *           "question_type": "form_completion",
                     *           "mode": "practice",
                     *           "cause": "SPELLING",
                     *           "suggested_cause": "SPELLING",
                     *           "cause_by": "system",
                     *           "code": null,
                     *           "excluded_reason": null,
                     *           "disputed": false,
                     *           "removed_reason": null,
                     *           "occurred_at": "2026-12-14T09:30:00Z",
                     *           "answers_locked": true
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["ErrorPatternDetail"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    setErrorPatternStatus: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The error pattern. */
                pattern_id: components["parameters"]["PatternId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "status": "fixed"
                 *     }
                 */
                "application/json": components["schemas"]["SetErrorPatternStatusRequest"];
            };
        };
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0501",
                     *       "skill": "listening",
                     *       "code": "FORM_COMPLETION",
                     *       "cause": "SPELLING",
                     *       "count_7d": 4,
                     *       "priority": 820,
                     *       "reasons": [
                     *         "REPEATED",
                     *         "RECENT"
                     *       ],
                     *       "status": "fixed",
                     *       "suggest_fixed": false,
                     *       "last_seen_at": "2026-12-14T09:30:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["ErrorPatternSummary"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The change does not fit the state (code INVALID_STATUS_CHANGE), for example `fixed` on a pattern that is already fixed. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    updateError: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The error. */
                error_id: components["parameters"]["ErrorId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "cause": "NOT_HEARD"
                 *     }
                 */
                "application/json": components["schemas"]["UpdateErrorRequest"];
            };
        };
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0601",
                     *       "pattern_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0501",
                     *       "skill": "listening",
                     *       "attempt_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0101",
                     *       "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
                     *       "question_number": 3,
                     *       "part": 1,
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *       "question_type": "form_completion",
                     *       "mode": "practice",
                     *       "cause": "NOT_HEARD",
                     *       "suggested_cause": "SPELLING",
                     *       "cause_by": "user",
                     *       "code": null,
                     *       "excluded_reason": null,
                     *       "disputed": false,
                     *       "removed_reason": null,
                     *       "occurred_at": "2026-12-14T09:30:00Z",
                     *       "answers_locked": false,
                     *       "given": "ten",
                     *       "correct": [
                     *         "nine"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["ErrorInstance"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description A field is invalid (code VALIDATION_FAILED). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    disputeError: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The error. */
                error_id: components["parameters"]["ErrorId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0601",
                     *       "pattern_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0501",
                     *       "skill": "listening",
                     *       "attempt_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0101",
                     *       "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
                     *       "question_number": 3,
                     *       "part": 1,
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *       "question_type": "form_completion",
                     *       "mode": "practice",
                     *       "cause": "SPELLING",
                     *       "suggested_cause": "SPELLING",
                     *       "cause_by": "system",
                     *       "code": null,
                     *       "excluded_reason": "DISPUTED",
                     *       "disputed": true,
                     *       "removed_reason": null,
                     *       "occurred_at": "2026-12-14T09:30:00Z",
                     *       "answers_locked": false,
                     *       "given": "ten",
                     *       "correct": [
                     *         "nine"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["ErrorInstance"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    withdrawErrorDispute: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The error. */
                error_id: components["parameters"]["ErrorId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0601",
                     *       "pattern_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0501",
                     *       "skill": "listening",
                     *       "attempt_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0101",
                     *       "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
                     *       "question_number": 3,
                     *       "part": 1,
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *       "question_type": "form_completion",
                     *       "mode": "practice",
                     *       "cause": "SPELLING",
                     *       "suggested_cause": "SPELLING",
                     *       "cause_by": "system",
                     *       "code": null,
                     *       "excluded_reason": null,
                     *       "disputed": false,
                     *       "removed_reason": null,
                     *       "occurred_at": "2026-12-14T09:30:00Z",
                     *       "answers_locked": false,
                     *       "given": "ten",
                     *       "correct": [
                     *         "nine"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["ErrorInstance"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getErrorStats: {
        parameters: {
            query?: {
                /** @description Period ending now. */
                range?: components["parameters"]["StatsRange"];
                /** @description Which attempts to count. */
                mode?: components["parameters"]["StatsMode"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "range": "30d",
                     *       "mode": "all",
                     *       "from": "2026-11-15T00:00:00Z",
                     *       "to": "2026-12-14T09:30:00Z",
                     *       "enough_data": true,
                     *       "min_answers": 30,
                     *       "totals": {
                     *         "answered": 120,
                     *         "wrong": 30,
                     *         "rate_per_100": 25
                     *       },
                     *       "previous": {
                     *         "answered": 100,
                     *         "wrong": 35,
                     *         "rate_per_100": 35
                     *       },
                     *       "by_skill": [
                     *         {
                     *           "skill": "listening",
                     *           "answered": 120,
                     *           "wrong": 30,
                     *           "rate_per_100": 25
                     *         },
                     *         {
                     *           "skill": "reading",
                     *           "answered": 0,
                     *           "wrong": 0,
                     *           "rate_per_100": null
                     *         }
                     *       ],
                     *       "by_cause": [
                     *         {
                     *           "cause": "SPELLING",
                     *           "count": 12,
                     *           "share": 0.4
                     *         }
                     *       ],
                     *       "other_count": 3,
                     *       "by_question_type": [
                     *         {
                     *           "question_type": "form_completion",
                     *           "answered": 40,
                     *           "wrong": 8,
                     *           "rate_per_100": 20
                     *         }
                     *       ],
                     *       "timeline": [
                     *         {
                     *           "date": "2026-12-14",
                     *           "answered": 20,
                     *           "wrong": 4
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["ErrorStats"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
}
