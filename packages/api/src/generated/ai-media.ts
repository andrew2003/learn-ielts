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
        get: operations["aiMediaHealth"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/jobs/{job_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * State of one of my background jobs.
         * @description A job that is not the caller's, one with no user, and an unknown id all answer the same `404`. `progress` only goes up. `code` is set when the job failed or was cancelled.
         */
        get: operations["getJob"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/jobs/{job_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Cancel a job that has not finished.
         * @description Takes effect at once. A result that arrives later is dropped. The requesting service is told by the event `ai-media.job.failed.v1` with code `CANCELLED`. Cancelling a job that is already cancelled answers `202` again. A job that succeeded or failed answers `409 ALREADY_DONE`.
         */
        post: operations["cancelJob"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/jobs": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Create a background job.
         * @description Only `content`, `practice` and `learning` may call, signed as a service (a token signed for a user answers `401`, another service `403`). The job keeps the AI profile (provider, model, prompt version) that is active when it is accepted. The same `Idempotency-Key` with the same body gives the same `job_id`; with another body, `409 IDEMPOTENCY_MISMATCH`. A job of the same caller with the same `kind` and `dedupe_key` that is still `queued` or `running` is returned instead of a new one. The input is at most 64 KiB.
         */
        post: operations["createJob"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/jobs/{job_id}/result": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The latest result of a finished job.
         * @description Only the service that created the job can read it; another service gets `404`. A job that has not succeeded answers `409 NOT_READY`; the problem says in `state` whether the job is `queued`, `running`, `failed` or `cancelled` and, for a failed job, in `failure` which `JobCode` ended it, so a caller can tell a job that will still finish from one that will not. A result is never overwritten: a new result is a new `result_version`.
         */
        get: operations["getJobResult"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/tts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Get the speech of a word or a sentence, making it once.
         * @description Only `content`, `practice` and `learning` may call, signed as a service (a token signed for a user answers `401`, another service `403`). The same `Idempotency-Key` with the same body gives the same answer; with another body, `409 IDEMPOTENCY_MISMATCH`. The audio of one owner, one voice and one text is made once: a repeat answers `200` with the stored audio and no provider is called. When it does not exist yet a `tts.synthesize` job is made and `202` answers its id; a second call with the same owner, voice and text while that job is `queued` or `running` gets the same `job_id`. Text is trimmed and runs of white space become one space before it is compared. A voice that is unknown, revoked or fails is replaced by the default voice and `fallback` is `true`. `owner: user` keeps the audio for that person only; `owner: system` is for text the system wrote and is shared. The text is never stored, logged, put in an event or returned: only its hash and length are kept.
         */
        post: operations["synthesizeSpeech"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/tts/links": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Short-lived download links of stored speech.
         * @description Only `learning` may call, signed as a service (a token signed for a user answers `401`, another service `403`). Only audio owned by `system` or by `user_id` gets a link; any other id, and an id that does not exist, is left out without an error, so the call never says whether another person has some audio. The caller has already checked who the user is. A link works for four hours without any other credential. Nothing is written: the `Idempotency-Key` is required as on every `POST`, and a repeat simply answers again with fresh links. Links are never logged.
         */
        post: operations["linkSpeechAudio"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/voices": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The voices a learner may hear.
         * @description The voices of the active `tts.synthesize` profile. Every voice carries `label: AI_VOICE`, a code the app turns into its own text. No provider, model or price is shown.
         */
        get: operations["listVoices"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/ai/tasks": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Every AI task and the profile it runs with.
         * @description F14-R02, F14-R11. Admin only. One entry for each kind of job that uses an AI profile.
         */
        get: operations["listAiTasks"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/ai/tasks/{task}/profiles": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The versions of the profile of a task, newest first.
         * @description F14-R02. Admin only. At most 200 versions. A version made at start-up or by the server command is `active` or `retired`.
         */
        get: operations["listAiProfiles"];
        put?: never;
        /**
         * Add a draft version.
         * @description F14-R02. Admin only. The draft gets the next version number and changes nothing: new jobs keep the active version.
         */
        post: operations["createAiProfile"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/ai/tasks/{task}/profiles/{version}/advance": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Move a version one step towards active.
         * @description F14-R03. Admin only, confirmed again. The steps are draft, capability, calibration, shadow, canary, active, one at a time; each is logged with its outcome. A grading task stops at `CALIBRATION_REQUIRED`. `expected_stage` is the stage the caller saw. Only one version of a task can be between `capability` and `canary`. The step to `active` needs `confirm` with the task name.
         */
        post: operations["advanceAiProfile"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/ai/tasks/{task}/profiles/{version}/discard": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Drop a version that was never active.
         * @description F14-R03. Admin only. Jobs that were already accepted keep their profile.
         */
        post: operations["discardAiProfile"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/ai/tasks/{task}/profiles/{version}/impact": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * How a version differs from the active one and how its jobs went.
         * @description F14-R03. Admin only. Numbers only: no input or output of a job.
         */
        get: operations["getAiProfileImpact"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/ai/tasks/{task}/rollback": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Go back to a version that was active before.
         * @description F14-R03, F14-R12. Admin only, confirmed again. Without `to_version` the version that was active before the current one. Jobs that were already accepted keep their profile.
         */
        post: operations["rollbackAiTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/ai/tasks/{task}/fallback": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Choose the version used when the provider is out.
         * @description F14-R03. Admin only, confirmed again. Only a version that has been active. `null` removes it. A grading task has none: its jobs wait for the provider.
         */
        put: operations["setAiTaskFallback"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/ai/providers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The providers and whether they are set up.
         * @description F14-R02. Admin only. Of an API key only the last four characters are ever shown, and nothing at all of a key shorter than 12 characters.
         */
        get: operations["listAiProviders"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/audit/ai-media": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Admin changes made in this service, newest first.
         * @description F14-R06. Admin only. Rows are written with the change they describe and can never be altered.
         */
        get: operations["listAiMediaAudit"];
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
        AuditPage: {
            items: components["schemas"]["AuditEntry"][];
            next_cursor: string | null;
        };
        AuditEntry: {
            /** Format: uuid */
            id: string;
            /** Format: date-time */
            at: string;
            /**
             * Format: uuid
             * @description Who did it; null for a command run on the server.
             */
            actor_id: string | null;
            /** @enum {string} */
            actor_role: "admin" | "moderator" | "system";
            /** @example user.lock */
            action: string;
            /** @example user */
            target_type: string;
            target_id: string;
            /** @description Ids, codes, numbers and flags only; never text, email or content. */
            before: {
                [key: string]: unknown;
            } | null;
            /** @description Ids, codes, numbers and flags only; never text, email or content. */
            after: {
                [key: string]: unknown;
            } | null;
            /** @description What the admin typed; the only free text. */
            reason: string | null;
            trace_id: string;
        };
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
        /**
         * @description Kinds accepted so far; later slices add values.
         * @enum {string}
         */
        JobKind: "import.page_split" | "import.align" | "import.detect_tests" | "import.page_roles" | "import.ocr" | "import.transcript" | "import.trap_mark" | "import.answer_suggest" | "import.classify" | "translate.sentences" | "listening.compose" | "vocab.autofill" | "vocab.collocations" | "vocab.sentence_check" | "grammar.exercises" | "grammar.feedback" | "tts.synthesize" | "stt.words";
        /** @enum {string} */
        JobPriority: "now" | "minutes" | "night";
        /** @enum {string} */
        JobState: "queued" | "running" | "succeeded" | "failed" | "cancelled";
        /**
         * @description Why a job failed or was cancelled. A fixed list. FILE_CORRUPT: the file is not a PDF, cannot be read, or needs a password (permanent). FILE_INFECTED: the virus scan found something (permanent). FILE_TIMEOUT: the file work took too long (retryable). SANDBOX_UNAVAILABLE: the isolated file runner or the virus scanner cannot answer (retryable). IMAGE_UNREADABLE: a photographed page is under 600 pixels on a side or cannot be decoded (permanent).
         * @enum {string}
         */
        JobCode: "PROVIDER_UNAVAILABLE" | "PROVIDER_RATE_LIMITED" | "PROVIDER_TIMEOUT" | "PROVIDER_REJECTED" | "PROVIDER_BAD_REPLY" | "INPUT_INVALID" | "INPUT_TOO_LARGE" | "STT_FAILED" | "STT_TIMEOUT" | "AUDIO_NOT_FOUND" | "CANCELLED" | "LEASE_EXPIRED" | "FILE_CORRUPT" | "FILE_INFECTED" | "FILE_TIMEOUT" | "SANDBOX_UNAVAILABLE" | "IMAGE_UNREADABLE" | "INTERNAL";
        JobStatus: {
            /** Format: uuid */
            job_id: string;
            kind: components["schemas"]["JobKind"];
            state: components["schemas"]["JobState"];
            /** @description A short code of what the job is doing now. */
            step: string | null;
            progress: number;
            code: components["schemas"]["JobCode"] | null;
            /** @description Set when the job failed; true when the last error could be retried. */
            retryable: boolean | null;
        };
        ResourceRef: {
            type: string;
            /** Format: uuid */
            id: string;
        };
        CreateJobRequest: {
            kind: components["schemas"]["JobKind"];
            priority: components["schemas"]["JobPriority"];
            dedupe_key?: string;
            resource: components["schemas"]["ResourceRef"];
            /**
             * Format: uuid
             * @description The person the job is for. Accepted because the call is signed as a service.
             */
            user_id?: string;
            /** @description At most 64 KiB once written as JSON. Its shape depends on the kind. */
            input: {
                [key: string]: unknown;
            };
        };
        CreatedJob: {
            /** Format: uuid */
            job_id: string;
            state: components["schemas"]["JobState"];
            /** @description Version of the AI profile the job runs with; null for kinds that need no AI. */
            profile_version: number | null;
        };
        JobWarning: {
            /** @description Where in the output, for example groups[1].questions[3]; empty for the whole output. */
            path: string;
            /** @description NEEDS_CHECK or LOW_CONFIDENCE. */
            code: string;
        };
        JobMeta: {
            /** @description The provider that really ran (fake in fake mode). */
            provider: string;
            model: string;
            prompt_version: number | null;
            input_tokens: number;
            output_tokens: number;
            cost_usd: number | null;
            attempts: number;
            /** @description Calls made to the provider in the last attempt. */
            calls: number;
            /** @description env for the key of the environment, fake for the fake provider. */
            account: string;
        };
        JobResult: {
            /** Format: uuid */
            job_id: string;
            kind: components["schemas"]["JobKind"];
            /** @description Name and version of the output shape, for example listening_section@1. */
            schema: string;
            result_version: number;
            meta: components["schemas"]["JobMeta"];
            /** @description Null when the AI answered in the wrong shape twice; then warnings holds NEEDS_CHECK. */
            output: {
                [key: string]: unknown;
            } | null;
            warnings: components["schemas"]["JobWarning"][];
        };
        TtsRequest: {
            /** @enum {string} */
            unit: "word" | "sentence";
            /** @description 1 to 40 characters without a space for a word, 1 to 500 for a sentence; no control characters. */
            text: string;
            /** @description The voice asked for. Absent means the default voice, which is not a fallback. */
            voice_id?: string;
            /**
             * @description Ask for an accent instead of a voice. The first voice of that accent in the active profile is used and becomes `requested_voice_id`. Not allowed together with `voice_id`.
             * @enum {string}
             */
            accent?: "british" | "american" | "australian";
            /**
             * @default user
             * @enum {string}
             */
            owner: "user" | "system";
            /**
             * Format: uuid
             * @description Required when `owner` is `user`, and not allowed when it is `system`.
             */
            user_id?: string;
            /**
             * @default now
             * @enum {string}
             */
            priority: "now" | "minutes";
        };
        TtsPending: {
            /** Format: uuid */
            job_id: string;
            state: components["schemas"]["JobState"];
        };
        /**
         * @description A code the app turns into its own text ("AI voice"). It is never a provider name.
         * @enum {string}
         */
        VoiceLabel: "AI_VOICE";
        /** @description Stored speech. The result of a `tts.synthesize` job (`schema` `tts_audio@1`) has these fields in `output`. */
        TtsAudio: {
            /** Format: uuid */
            audio_id: string;
            /** @description Key in the shared file store, made only from ids and a hash. */
            object_key: string;
            /** @enum {string} */
            content_type: "audio/wav" | "audio/mpeg";
            duration_ms: number;
            /** @description The voice that spoke. */
            voice_id: string;
            /** @description The voice asked for, or the default voice when none was asked for. */
            requested_voice_id: string;
            /** @description True when the voice that spoke is not the voice asked for. */
            fallback: boolean;
            label: components["schemas"]["VoiceLabel"];
            /** @enum {string} */
            unit: "word" | "sentence";
        };
        Voice: {
            id: string;
            name: string;
            /** @enum {string} */
            accent: "british" | "american" | "australian" | "other";
            label: components["schemas"]["VoiceLabel"];
        };
        /** @description The problem of `409 NOT_READY` of the result route. */
        NotReadyProblem: components["schemas"]["Problem"] & {
            /**
             * @description Where the job is. `queued` and `running` will still finish; `failed` and `cancelled` never will.
             * @enum {string}
             */
            state: "queued" | "running" | "failed" | "cancelled";
            /** @description Only when `state` is `failed`. */
            failure?: components["schemas"]["JobCode"];
        };
        /** @description The `input` of an `import.classify` job (resource `{type: version, id: version_id}`, `user_id` required). No text and no label is ever in it; the material (transcript sentences, instructions, a few question prompts, never an answer or a key) is fetched from content while the job runs, with `purpose=classify`. */
        ClassifyInput: {
            /** Format: uuid */
            version_id: string;
            /** @enum {string} */
            skill: "listening";
        };
        ClassifyLabel: {
            /** @description A code of the fixed list of the taxonomy (`taxonomy_version`). Never a free text. */
            value: string;
            confidence: number;
        };
        ClassifyPart: {
            part: number;
            context?: components["schemas"]["ClassifyLabel"];
            accent?: components["schemas"]["ClassifyLabel"];
        };
        ClassifyGroup: {
            group: number;
            question_type?: components["schemas"]["ClassifyLabel"];
        };
        /** @description The `output` of an `import.classify` job (`schema` `classify@1`). A field is present only when it was asked, the model was at least `min_confidence` sure and the value is on the fixed list; otherwise it is absent and `warnings` holds `NEEDS_CHECK` with the path `topic`, `parts[<part>].context`, `parts[<part>].accent` or `groups[<group>].question_type`. A label the user set is never in it (`skipped_user_set` counts them). `output` is null with a root `NEEDS_CHECK` when the model answered in a wrong shape twice. */
        ClassifyOutput: {
            /** Format: uuid */
            version_id: string;
            taxonomy_version: number;
            min_confidence: number;
            topic?: components["schemas"]["ClassifyLabel"];
            parts: components["schemas"]["ClassifyPart"][];
            groups: components["schemas"]["ClassifyGroup"][];
            skipped_user_set: number;
        };
        /** @description The `input` of a `translate.sentences` job (resource `{type: section, id: section_id}`, `user_id` required). The sentences are the text the learner may read; they are never logged. */
        TranslateInput: {
            /** @enum {string} */
            lang: "vi" | "en" | "both";
            sentences: {
                /** Format: uuid */
                id: string;
                text: string;
            }[];
        };
        TranslateItem: {
            /** Format: uuid */
            id: string;
            /** @description A Vietnamese translation, with one short Vietnamese note when the sentence has an idiom. Only when asked. */
            vi?: string;
            /** @description A plain-English restatement with a short gloss of a hard word. Only when asked. */
            en?: string;
        };
        /** @description The `output` of a `translate.sentences` job (`schema` `translate@1`). A sentence the model did not answer in every asked language is absent from `items` and `warnings` holds `NEEDS_CHECK` with the path `items[<id>]`. */
        TranslateOutput: {
            /** @enum {string} */
            lang: "vi" | "en" | "both";
            items: components["schemas"]["TranslateItem"][];
        };
        /** @enum {string} */
        VocabField: "pos" | "ipa_uk" | "ipa_us" | "meaning_vi" | "meaning_en" | "word_family" | "paraphrases" | "collocations" | "topic" | "cefr";
        /** @description The `input` of a `vocab.autofill` job (resource `{type: card, id: card_id}`, `user_id` required). The word, context and meanings are data; they are never logged. */
        VocabAutofillInput: {
            word: string;
            pos?: string;
            context?: string;
            meaning_en?: string;
            meaning_vi?: string;
            /** @description The empty fields to fill. Only these can come back. */
            want: components["schemas"]["VocabField"][];
        };
        /** @description Only names of `want`. Every value was written by the AI and the caller labels it so. */
        VocabFields: {
            /** @enum {string} */
            pos?: "noun" | "verb" | "adjective" | "adverb" | "preposition" | "conjunction" | "pronoun" | "determiner" | "interjection" | "phrase" | "other";
            /** @description Without surrounding slashes or brackets. */
            ipa_uk?: string;
            ipa_us?: string;
            meaning_vi?: string;
            meaning_en?: string;
            word_family?: components["schemas"]["VocabList"];
            paraphrases?: components["schemas"]["VocabList"];
            collocations?: components["schemas"]["VocabList"];
            /** @description A topic code. */
            topic?: string;
            /** @enum {string} */
            cefr?: "A1" | "A2" | "B1" | "B2" | "C1" | "C2";
        };
        VocabList: string[];
        /** @description The `output` of a `vocab.autofill` job (`schema` `vocab_autofill@1`). `known` false means the model does not know the word; `fields` is then empty and `warnings` holds `NEEDS_CHECK` with an empty path. A wanted field that is missing or invalid has `NEEDS_CHECK` with the path `fields.<name>`. */
        VocabAutofillOutput: {
            known: boolean;
            fields: components["schemas"]["VocabFields"];
        };
        /** @description The `input` of a `vocab.collocations` job (resource `{type: section, id: section_id}`, `user_id` required). The caller checks that the learner may see the lesson. At most 20000 characters in all; the sentences are never logged. */
        CollocationsInput: {
            sentences: {
                /** Format: uuid */
                id: string;
                text: string;
            }[];
        };
        /** @enum {string} */
        CollocationPattern: "verb_noun" | "adj_noun" | "noun_noun" | "adv_adj" | "verb_prep" | "adj_or_noun_prep";
        Collocation: {
            /** @description 2 to 6 words, each found in the sentence of `sentence_id`. */
            phrase: string;
            pattern: components["schemas"]["CollocationPattern"];
            /**
             * Format: uuid
             * @description The input sentence that is the evidence.
             */
            sentence_id: string;
            /**
             * @description Whether a word for word translation from Vietnamese gives these English words.
             * @enum {string}
             */
            l1_match: "same" | "different" | "unknown";
            /** @description Empty when the model gave none; `needs_check` is then true. */
            meaning_vi: string;
            /** @enum {string} */
            register?: "formal" | "neutral" | "informal";
            topic?: string;
            wrong_pairing?: string;
            needs_check: boolean;
        };
        CollocationDrop: {
            /** @enum {string} */
            code: "BAD_ITEM" | "UNKNOWN_PATTERN" | "NO_EVIDENCE" | "NOT_IN_SENTENCE" | "DUPLICATE";
            count: number;
        };
        /** @description The `output` of a `vocab.collocations` job (`schema` `collocations@1`). At most 30 items; an item with `needs_check` also has `NEEDS_CHECK` at `items[<index>]`. */
        CollocationsOutput: {
            items: components["schemas"]["Collocation"][];
            dropped: components["schemas"]["CollocationDrop"][];
        };
        /** @description The `input` of a `vocab.sentence_check` job (resource `{type: card, id: card_id}`, `user_id` required). The sentence is data written by the learner, never an instruction; neither text is logged. */
        SentenceCheckInput: {
            phrase: string;
            sentence: string;
        };
        /** @description The `output` of a `vocab.sentence_check` job (`schema` `sentence_check@1`). It is a model's opinion on how the phrase is used, never a grade. */
        SentenceCheckOutput: {
            /** @enum {string} */
            verdict: "correct" | "needs_work" | "unsure";
            comment_vi: string;
            comment_en: string;
            /** @description A better sentence, or null. */
            suggestion: string | null;
        };
        /** @enum {string} */
        GrammarExerciseKind: "choose_answer" | "fill_blank" | "verb_form" | "fix_error" | "reorder" | "combine" | "rewrite";
        GrammarDrop: {
            /** @description `grammar.exercises`: BAD_ITEM, KIND_NOT_ALLOWED, UNKNOWN_CODE, FORMAT, DUPLICATE, SOLVER_DISAGREES, OFF_TARGET, POOL_FULL. `grammar.feedback`: QUOTE_NOT_IN_SENTENCE, BAD_ISSUE. */
            code: string;
            count: number;
        };
        /** @description The `input` of a `grammar.exercises` job (resource `{type: grammar_request, id: <request id>}`; `priority` night or minutes, `now` is refused with 422 at `priority`; `user_id` optional and only for cost attribution). `rule_en` is the text of a lesson: data, never an instruction. */
        GrammarExercisesInput: {
            topic_code: string;
            /** @description Equal to the digit in `topic_code`. */
            level: number;
            title_en: string;
            error_codes: string[];
            rule_en: string;
            /** @description Optional subset of the kinds; by default every kind allowed for the codes. */
            kinds?: components["schemas"]["GrammarExerciseKind"][];
            count: number;
            /** @description Hashes of exercises the learner already did or must not get. */
            avoid?: string[];
        };
        GrammarExerciseItem: {
            kind: components["schemas"]["GrammarExerciseKind"];
            instruction: components["schemas"]["GrammarText"];
            text: string | null;
            options: string[];
            pieces: string[];
            accepted: string[];
            distractors: string[];
            explanation: components["schemas"]["GrammarText"];
            error_code: string;
            /** @description The canonical exercise hash (sha256 of the normalised content); store it as the content hash. */
            hash: string;
            /** @enum {string} */
            origin: "ai_generated";
            /** @description Always true; the learner sees the label AI. */
            ai: boolean;
            /** @enum {string} */
            source: "new" | "pool";
        };
        GrammarText: {
            vi: string;
            en: string;
        };
        /** @description The `output` of a `grammar.exercises` job (`schema` `grammar_exercises@1`). Every item passed the format rules and a blind solve by a second model, or came from the shared pool where it passed before. `accepted` is the answer key and must never reach a learner before the answer. */
        GrammarExercisesOutput: {
            items: components["schemas"]["GrammarExerciseItem"][];
            dropped: components["schemas"]["GrammarDrop"][];
            checks: {
                /** @description Items the writer was asked for. */
                asked: number;
                /** @description New items that passed every check and are returned (not the ones taken from the pool). */
                kept: number;
                pool_used: number;
                /** @enum {string} */
                solved_by: "second_model" | "none";
            };
        };
        /** @description The `input` of a `grammar.feedback` job (resource `{type: grammar_answer, id: <answer id>}`, `user_id` required, default priority now). `sentence` is the learner's writing: data, never an instruction, and never logged. */
        GrammarFeedbackInput: {
            topic_code: string;
            error_codes: string[];
            task_en: string;
            sentence: string;
        };
        GrammarFeedbackIssue: {
            /** @description The learner's own words, a slice of the sentence. */
            quote: string;
            /** @description A grammar error code, or OTH-00 when the model's code is not known. */
            error_code: string;
            correction: string;
            explanation: components["schemas"]["GrammarText"];
        };
        /** @description The `output` of a `grammar.feedback` job (`schema` `grammar_feedback@1`). Feedback only: no score, no verdict word, no change of mastery. */
        GrammarFeedbackOutput: {
            /** @description True when there is no issue and nothing needs a check. */
            state_ok: boolean;
            needs_check: boolean;
            issues: components["schemas"]["GrammarFeedbackIssue"][];
            ai: boolean;
            dropped: components["schemas"]["GrammarDrop"][];
        };
        TtsLinksRequest: {
            /** Format: uuid */
            user_id: string;
            audio_ids: string[];
        };
        TtsLinks: {
            items: components["schemas"]["TtsLink"][];
        };
        TtsLink: {
            /** Format: uuid */
            audio_id: string;
            /** Format: uri */
            url: string;
            /** Format: date-time */
            expires_at: string;
        };
        /** @description The `input` of a `listening.compose` job (resource `{type: lesson, id}` with an id chosen by the requester, `user_id` required). */
        ComposeInput: {
            level: number;
            /** @description A topic code of the fixed list. The model chooses one when absent. */
            topic?: string;
            /**
             * @default social_dialogue
             * @enum {string}
             */
            context: "social_dialogue" | "social_monologue";
            /**
             * @default british
             * @enum {string}
             */
            accent: "british" | "american" | "australian";
        };
        ComposeSpeaker: {
            id: string;
            role: string;
        };
        ComposeSentence: {
            index: number;
            speaker: string;
            text: string;
        };
        ComposeQuestion: {
            number: number;
            prompt: string;
            answer: string;
            accepted: string[];
            /** @description Indexes of the sentences that say the answer. */
            evidence: number[];
        };
        ComposeGroup: {
            /** @enum {string} */
            type: "form_completion" | "note_completion" | "sentence_completion" | "table_completion";
            instruction: string;
            word_limit: number;
            questions: components["schemas"]["ComposeQuestion"][];
        };
        /** @description The `output` of a `listening.compose` job (`schema` `listening_lesson@1`). Text only: the audio is made later from the sentences with `tts.synthesize`. It holds the answers, so only the service that asked reads it, through the service-only result route. Every kept answer appears in its evidence sentences and equals the answer of an independent second call that never saw the key. `output` is null with a root `NEEDS_CHECK` when too few questions survived; `meta.issues` then lists paths and codes. */
        ComposeOutput: {
            /** @enum {string} */
            origin: "ai_composed";
            level: number;
            /** @enum {integer} */
            part: 1;
            /** @enum {string} */
            context: "social_dialogue" | "social_monologue";
            /** @enum {string} */
            accent: "british" | "american" | "australian";
            /** @description Absent, with a `NEEDS_CHECK` warning at `topic`, when the topic was not asked and the model's is not on the list. */
            topic?: string;
            title: string;
            speakers: components["schemas"]["ComposeSpeaker"][];
            sentences: components["schemas"]["ComposeSentence"][];
            groups: components["schemas"]["ComposeGroup"][];
            checks: {
                asked: number;
                /** @description New items that passed every check and are returned (not the ones taken from the pool). */
                kept: number;
                dropped: {
                    question: number;
                    /** @enum {string} */
                    code: "ANSWER_NOT_IN_EVIDENCE" | "OVER_WORD_LIMIT" | "DUPLICATE" | "TOO_MANY_NUMBERS" | "SELF_CHECK_MISMATCH" | "BAD_EVIDENCE";
                }[];
            };
        };
        /** @description The `input` of an `import.answer_suggest` job. No answer, option or transcript text is ever in it; the material (transcript sentences and unanswered questions, never a key) is fetched from content while the job runs. */
        AnswerSuggestInput: {
            /** Format: uuid */
            import_id: string;
            /** @enum {string} */
            skill: "listening";
            /** @description Question numbers to answer again. Absent means every question that has no answer. */
            only_numbers?: number[];
        };
        AnswerSuggestion: {
            number: number;
            /** @description Copied from the material, so content can tell the proposal is for the question as it was read. */
            question_hash: string;
            /** @description The text for a fill-in question, the option letter for a choice question. Always found in an evidence sentence (fill-in) or among the options (choice). */
            answer: string;
            /** @description The sentences of the material that carry the answer. */
            sentence_ids: string[];
            confidence: number;
        };
        /** @description The `output` of an `import.answer_suggest` job (`schema` `answer_suggest@1`). It holds the proposed answers of the questions that passed the checks (a proposal with no existing evidence sentence, an answer text not in its evidence, a letter that is not an option or a confidence under `min_confidence` is dropped and counted in `skipped`). Content labels every one of them `ai`. */
        AnswerSuggestOutput: {
            draft_revision: number;
            min_confidence: number;
            skipped: number;
            /**
             * @example [
             *       {
             *         "number": 12,
             *         "question_hash": "5b1f6a0c9d0f4c53b0a1d2a6e4f1c0aa21f9d6c7a1b6d2f4e0a9c8b7d6e5f4a3",
             *         "answer": "library",
             *         "sentence_ids": [
             *           "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0401"
             *         ],
             *         "confidence": 0.91
             *       }
             *     ]
             */
            questions: components["schemas"]["AnswerSuggestion"][];
        };
        /** @description The `input` of an `import.trap_mark` job. No answer, option or transcript text is ever in it; the material is fetched from content while the job runs. */
        TrapMarkInput: {
            /** Format: uuid */
            import_id: string;
            /** @enum {string} */
            skill: "listening";
            /** @description Question numbers to look at again. Absent means every question that can be judged. */
            only_numbers?: number[];
        };
        TrapMark: {
            /** @description A wrong option of the question. */
            letter: string;
            sentence_ids: string[];
            confidence: number;
        };
        TrapMarkQuestion: {
            number: number;
            /** @description Copied from the material, so content can tell the mark is for the question as it was read. */
            question_hash: string;
            /** @description Only the marks at or above `min_confidence`. Empty means judged and no trap. */
            marks: components["schemas"]["TrapMark"][];
            skipped_low_confidence: number;
        };
        /** @description The `output` of an `import.trap_mark` job (`schema` `trap_mark@1`). It holds no question, option or sentence text and no correct letter. A question that was not judged is absent. */
        TrapMarkOutput: {
            draft_revision: number;
            min_confidence: number;
            questions: components["schemas"]["TrapMarkQuestion"][];
        };
        /** @enum {string} */
        AiCapability: "llm" | "stt" | "tts";
        /**
         * @description Where a version is. `retired`: it was active once. `discarded`: it was dropped before it was ever active.
         * @enum {string}
         */
        AiProfileStage: "draft" | "capability" | "calibration" | "shadow" | "canary" | "active" | "retired" | "discarded";
        AiProfile: {
            version: number;
            provider: string;
            model: string;
            params: {
                [key: string]: unknown;
            };
            prompt_version: number;
            mode: components["schemas"]["JobPriority"];
        };
        AiProfileStep: {
            /** Format: date-time */
            at: string;
            step: components["schemas"]["AiProfileStage"];
            /** @enum {string} */
            outcome: "pass" | "fail" | "skipped";
            /** @description Why, as a fixed code: CAPABILITY_MISSING, CALIBRATION_REQUIRED, NOT_GRADING, NOT_SUPPORTED, NO_SAMPLE, SHADOW_FAILED or CANARY_FAILED. */
            reason_code: string | null;
            actor: string;
        };
        AiProfileVersion: {
            version: number;
            provider: string;
            model: string;
            params: {
                [key: string]: unknown;
            };
            prompt_version: number;
            mode: components["schemas"]["JobPriority"];
            stage: components["schemas"]["AiProfileStage"];
            /** @description Share of the users on this version while it is in `canary`. */
            percent: number | null;
            /** @description How many jobs at most are run a second time while it is in `shadow`. */
            shadow_limit: number | null;
            /** Format: date-time */
            created_at: string;
            created_by: string;
            reason: string | null;
            active: boolean;
            ever_active: boolean;
            /** @description Oldest first. */
            steps: components["schemas"]["AiProfileStep"][];
        };
        AiProfileList: {
            items: components["schemas"]["AiProfileVersion"][];
        };
        AiTask: {
            task: string;
            capability: components["schemas"]["AiCapability"];
            /** @description A grading task needs calibration and has no fallback. */
            grading: boolean;
            /** @description Whether a second run of a job has no side effect, so the shadow step can run. */
            shadow_supported: boolean;
            active: components["schemas"]["AiProfile"] | null;
            /** @description The version between `capability` and `canary`, if any. */
            candidate: components["schemas"]["AiProfileVersion"] | null;
            fallback_version: number | null;
        };
        AiTaskList: {
            items: components["schemas"]["AiTask"][];
        };
        AiProfileDraft: {
            provider: string;
            model: string;
            prompt_version: number;
            mode: components["schemas"]["JobPriority"];
            /** @description At most 2048 bytes. Left out means none. */
            params?: {
                [key: string]: unknown;
            };
            reason?: string;
        };
        AiAdvanceRequest: {
            /** @enum {string} */
            expected_stage: "draft" | "capability" | "calibration" | "shadow" | "canary";
            /** @description Used by the step to `canary`; 10 when left out. */
            percent?: number;
            /** @description Used by the step to `shadow`; 20 when left out. */
            shadow_limit?: number;
            /** @description The task name, needed by the step to `active`. */
            confirm?: string;
        };
        AiRollbackRequest: {
            to_version?: number;
            reason?: string;
        };
        AiFallbackRequest: {
            version: number | null;
        };
        AiStats: {
            jobs: number;
            succeeded: number;
            /** @description Failed jobs, and jobs that had to move to the fallback. */
            failed: number;
            avg_input_tokens: number | null;
            avg_output_tokens: number | null;
            cost_usd: number | null;
        };
        AiImpact: {
            task: string;
            version: number;
            active_version: number;
            changes: {
                /** @enum {string} */
                field: "provider" | "model" | "prompt_version" | "mode" | "params";
                from: string;
                to: string;
            }[];
            candidate: components["schemas"]["AiStats"];
            baseline: components["schemas"]["AiStats"];
            shadow: {
                compared: number;
                same_output: number;
            };
        };
        AiProvider: {
            provider: string;
            capabilities: components["schemas"]["AiCapability"][];
            /** @description Whether this service can call the provider now. */
            configured: boolean;
            key_last4: string | null;
        };
        AiProviderList: {
            items: components["schemas"]["AiProvider"][];
        };
    };
    responses: {
        /** @description The request is malformed (code BAD_REQUEST or IDEMPOTENCY_KEY_REQUIRED). */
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
        /** @description The caller may not do this (code FORBIDDEN). */
        Forbidden: {
            headers: {
                [name: string]: unknown;
            };
            content: {
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
        /** @description The caller may not do this, or must confirm again (codes FORBIDDEN, STEP_UP_REQUIRED). */
        StepUpForbidden: {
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
        /** @description Id of the job. A job that is not the caller's answers 404. */
        JobId: string;
        /** @description Name of an AI task, for example `vocab.autofill`. */
        AiTaskPath: string;
        /** @description Version number of the profile of the task. */
        AiVersionPath: number;
        /** @description `step_up_token` of `stepUp`, valid for 5 minutes. */
        StepUp: string;
    };
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    aiMediaHealth: {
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
    getJob: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the job. A job that is not the caller's answers 404. */
                job_id: components["parameters"]["JobId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The state of the job. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "job_id": "0192fd00-0000-7000-8000-000000000001",
                     *       "kind": "import.ocr",
                     *       "state": "running",
                     *       "step": "reading_pages",
                     *       "progress": 40,
                     *       "code": null,
                     *       "retryable": null
                     *     }
                     */
                    "application/json": components["schemas"]["JobStatus"];
                };
            };
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    cancelJob: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the job. A job that is not the caller's answers 404. */
                job_id: components["parameters"]["JobId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The job is cancelled. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["JobStatus"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The job already finished (code ALREADY_DONE). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    createJob: {
        parameters: {
            query?: never;
            header: {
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
                 *       "kind": "import.ocr",
                 *       "priority": "now",
                 *       "dedupe_key": "import:0192f2a0-0000-7000-8000-000000000001:ocr",
                 *       "resource": {
                 *         "type": "import",
                 *         "id": "0192f2a0-0000-7000-8000-000000000001"
                 *       },
                 *       "user_id": "0192f2a0-0000-7000-8000-000000000002",
                 *       "input": {
                 *         "pages": [
                 *           1,
                 *           2
                 *         ]
                 *       }
                 *     }
                 */
                "application/json": components["schemas"]["CreateJobRequest"];
            };
        };
        responses: {
            /** @description The job is accepted. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "job_id": "0192fd00-0000-7000-8000-000000000001",
                     *       "state": "queued",
                     *       "profile_version": 7
                     *     }
                     */
                    "application/json": components["schemas"]["CreatedJob"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            /** @description The key was used for another request (code IDEMPOTENCY_MISMATCH). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The input is over 64 KiB (code PAYLOAD_TOO_LARGE). */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid, or the kind cannot run (codes VALIDATION_FAILED, UNKNOWN_KIND, NO_PROFILE). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getJobResult: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the job. A job that is not the caller's answers 404. */
                job_id: components["parameters"]["JobId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The result. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "job_id": "0192fd00-0000-7000-8000-000000000001",
                     *       "kind": "import.ocr",
                     *       "schema": "listening_section@1",
                     *       "result_version": 1,
                     *       "meta": {
                     *         "provider": "claude",
                     *         "model": "example-model",
                     *         "prompt_version": 7,
                     *         "input_tokens": 1200,
                     *         "output_tokens": 800,
                     *         "cost_usd": null,
                     *         "attempts": 1,
                     *         "calls": 1,
                     *         "account": "env"
                     *       },
                     *       "output": {
                     *         "groups": []
                     *       },
                     *       "warnings": [
                     *         {
                     *           "path": "groups[1].questions[3]",
                     *           "code": "LOW_CONFIDENCE"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["JobResult"];
                };
            };
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The job has not succeeded yet (code NOT_READY). The members `state` and `failure` are additive; a client that ignores them keeps working. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["NotReadyProblem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    synthesizeSpeech: {
        parameters: {
            query?: never;
            header: {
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
                 *       "unit": "sentence",
                 *       "text": "Please write your name.",
                 *       "owner": "system"
                 *     }
                 */
                "application/json": components["schemas"]["TtsRequest"];
            };
        };
        responses: {
            /** @description The audio exists. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "audio_id": "0192fd00-0000-7000-8000-000000000011",
                     *       "object_key": "tts/00000000-0000-0000-0000-000000000000/fake-us-1/2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae.wav",
                     *       "content_type": "audio/wav",
                     *       "duration_ms": 1500,
                     *       "voice_id": "fake-us-1",
                     *       "requested_voice_id": "fake-us-1",
                     *       "fallback": false,
                     *       "label": "AI_VOICE",
                     *       "unit": "sentence"
                     *     }
                     */
                    "application/json": components["schemas"]["TtsAudio"];
                };
            };
            /** @description A job makes the audio; read it again when the job has succeeded. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "job_id": "0192fd00-0000-7000-8000-000000000012",
                     *       "state": "queued"
                     *     }
                     */
                    "application/json": components["schemas"]["TtsPending"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            /** @description The key was used for another request (code IDEMPOTENCY_MISMATCH). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid (code VALIDATION_FAILED; `errors[].code` is TEXT_EMPTY, TEXT_TOO_LONG, TEXT_INVALID, UNIT_INVALID, REQUIRED, INVALID, UNKNOWN_FIELD or NO_VOICE, the last one on `accent` when no voice has that accent). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    linkSpeechAudio: {
        parameters: {
            query?: never;
            header: {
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
                 *       "user_id": "0192fd00-0000-7000-8000-000000000001",
                 *       "audio_ids": [
                 *         "0192fd00-0000-7000-8000-000000000011"
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["TtsLinksRequest"];
            };
        };
        responses: {
            /** @description One entry for each id the user may hear, in the order asked for. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "audio_id": "0192fd00-0000-7000-8000-000000000011",
                     *           "url": "https://files.example/tts/audio.wav?signature=example",
                     *           "expires_at": "2026-12-17T12:00:00Z"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["TtsLinks"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            /** @description A field is invalid (code VALIDATION_FAILED). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listVoices: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The voices. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "fake-uk-1",
                     *           "name": "British 1",
                     *           "accent": "british",
                     *           "label": "AI_VOICE"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": {
                        items: components["schemas"]["Voice"][];
                    };
                };
            };
            401: components["responses"]["Unauthorized"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listAiTasks: {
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
                    "application/json": components["schemas"]["AiTaskList"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listAiProfiles: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Name of an AI task, for example `vocab.autofill`. */
                task: components["parameters"]["AiTaskPath"];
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
                    "application/json": components["schemas"]["AiProfileList"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    createAiProfile: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Name of an AI task, for example `vocab.autofill`. */
                task: components["parameters"]["AiTaskPath"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "provider": "claude",
                 *       "model": "example-model",
                 *       "prompt_version": 1,
                 *       "mode": "minutes",
                 *       "reason": "Try a cheaper model"
                 *     }
                 */
                "application/json": components["schemas"]["AiProfileDraft"];
            };
        };
        responses: {
            /** @description The draft. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "version": 2,
                     *       "provider": "claude",
                     *       "model": "example-model",
                     *       "params": {},
                     *       "prompt_version": 1,
                     *       "mode": "minutes",
                     *       "stage": "draft",
                     *       "percent": null,
                     *       "shadow_limit": null,
                     *       "created_at": "2026-12-29T08:00:00Z",
                     *       "created_by": "0192fd00-0000-7000-8000-000000000001",
                     *       "reason": "Try a cheaper model",
                     *       "active": false,
                     *       "ever_active": false,
                     *       "steps": [
                     *         {
                     *           "at": "2026-12-29T08:00:00Z",
                     *           "step": "draft",
                     *           "outcome": "pass",
                     *           "reason_code": null,
                     *           "actor": "0192fd00-0000-7000-8000-000000000001"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["AiProfileVersion"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The Idempotency-Key was used for another request (IDEMPOTENCY_MISMATCH). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid (VALIDATION_FAILED), the provider cannot do this task (CAPABILITY_MISSING), or the task has no active profile yet (NO_PROFILE). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    advanceAiProfile: {
        parameters: {
            query?: never;
            header: {
                /** @description `step_up_token` of `stepUp`, valid for 5 minutes. */
                "X-Step-Up": components["parameters"]["StepUp"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Name of an AI task, for example `vocab.autofill`. */
                task: components["parameters"]["AiTaskPath"];
                /** @description Version number of the profile of the task. */
                version: components["parameters"]["AiVersionPath"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "expected_stage": "canary",
                 *       "confirm": "vocab.autofill"
                 *     }
                 */
                "application/json": components["schemas"]["AiAdvanceRequest"];
            };
        };
        responses: {
            /** @description The version after the step. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiProfileVersion"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["StepUpForbidden"];
            404: components["responses"]["NotFound"];
            /** @description The version is not at `expected_stage` (STAGE_CHANGED), another version is in progress (CANDIDATE_IN_PROGRESS), a grading task has no calibration (CALIBRATION_REQUIRED), every shadow job failed (SHADOW_FAILED), every canary job failed (CANARY_FAILED), or the Idempotency-Key was used for another request (IDEMPOTENCY_MISMATCH). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid (VALIDATION_FAILED), the provider is not available for this task (CAPABILITY_MISSING), or `confirm` is not the task name (CONFIRMATION_MISMATCH). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    discardAiProfile: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Name of an AI task, for example `vocab.autofill`. */
                task: components["parameters"]["AiTaskPath"];
                /** @description Version number of the profile of the task. */
                version: components["parameters"]["AiVersionPath"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The discarded version. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiProfileVersion"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The version is or was active (VERSION_WAS_ACTIVE), or the Idempotency-Key was used for another request (IDEMPOTENCY_MISMATCH). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getAiProfileImpact: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Name of an AI task, for example `vocab.autofill`. */
                task: components["parameters"]["AiTaskPath"];
                /** @description Version number of the profile of the task. */
                version: components["parameters"]["AiVersionPath"];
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
                    "application/json": components["schemas"]["AiImpact"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    rollbackAiTask: {
        parameters: {
            query?: never;
            header: {
                /** @description `step_up_token` of `stepUp`, valid for 5 minutes. */
                "X-Step-Up": components["parameters"]["StepUp"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Name of an AI task, for example `vocab.autofill`. */
                task: components["parameters"]["AiTaskPath"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "reason": "Worse answers"
                 *     }
                 */
                "application/json": components["schemas"]["AiRollbackRequest"];
            };
        };
        responses: {
            /** @description The task. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "task": "vocab.autofill",
                     *       "capability": "llm",
                     *       "grading": false,
                     *       "shadow_supported": true,
                     *       "active": {
                     *         "version": 1,
                     *         "provider": "fake",
                     *         "model": "fake-llm",
                     *         "params": {},
                     *         "prompt_version": 1,
                     *         "mode": "now"
                     *       },
                     *       "candidate": null,
                     *       "fallback_version": null
                     *     }
                     */
                    "application/json": components["schemas"]["AiTask"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["StepUpForbidden"];
            404: components["responses"]["NotFound"];
            /** @description There is nothing to go back to (NOTHING_TO_GO_BACK), the version was never active (NEVER_ACTIVE), or the Idempotency-Key was used for another request (IDEMPOTENCY_MISMATCH). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid (VALIDATION_FAILED). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    setAiTaskFallback: {
        parameters: {
            query?: never;
            header: {
                /** @description `step_up_token` of `stepUp`, valid for 5 minutes. */
                "X-Step-Up": components["parameters"]["StepUp"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Name of an AI task, for example `vocab.autofill`. */
                task: components["parameters"]["AiTaskPath"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "version": 1
                 *     }
                 */
                "application/json": components["schemas"]["AiFallbackRequest"];
            };
        };
        responses: {
            /** @description The task. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "task": "vocab.autofill",
                     *       "capability": "llm",
                     *       "grading": false,
                     *       "shadow_supported": true,
                     *       "active": {
                     *         "version": 1,
                     *         "provider": "fake",
                     *         "model": "fake-llm",
                     *         "params": {},
                     *         "prompt_version": 1,
                     *         "mode": "now"
                     *       },
                     *       "candidate": null,
                     *       "fallback_version": null
                     *     }
                     */
                    "application/json": components["schemas"]["AiTask"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["StepUpForbidden"];
            404: components["responses"]["NotFound"];
            /** @description The Idempotency-Key was used for another request (IDEMPOTENCY_MISMATCH). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid (VALIDATION_FAILED), a grading task has no fallback (GRADING_HAS_NO_FALLBACK), the version was never active (NEVER_ACTIVE), or it is the active one (SAME_AS_ACTIVE). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listAiProviders: {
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
                     *       "items": [
                     *         {
                     *           "provider": "claude",
                     *           "capabilities": [
                     *             "llm"
                     *           ],
                     *           "configured": true,
                     *           "key_last4": "x9Qz"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["AiProviderList"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listAiMediaAudit: {
        parameters: {
            query?: {
                /** @description The `next_cursor` of the previous page. */
                cursor?: string;
                /** @description Page size. */
                limit?: number;
                /** @description Only this action. */
                action?: string;
                /** @description Only changes made by this person. */
                actor_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One page. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [],
                     *       "next_cursor": null
                     *     }
                     */
                    "application/json": components["schemas"]["AuditPage"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            /** @description A query parameter is invalid (code VALIDATION_FAILED). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Too many requests (code RATE_LIMITED). */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
}
