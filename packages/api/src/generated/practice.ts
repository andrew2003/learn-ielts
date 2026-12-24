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
        get: operations["practiceHealth"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Create an attempt for a section.
         * @description Creates an attempt and gives the first `lease_token`. An exam attempt starts in `sound_check`; a practice attempt starts in `practicing` (no sound check, no server clock). The same `Idempotency-Key` again returns the same attempt and the same token with 200. `timer_ms`, `reveal` and `target.type: question_groups` are for `mode: practice` only; in `exam` mode they answer 422 with code NOT_ALLOWED_IN_EXAM on the field. A practice attempt does not take the open-exam slot. A section that is not visible to the caller answers 404, never 403.
         */
        post: operations["createAttempt"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * State, server clock and lease of an attempt.
         * @description The remaining time is counted by the server. `lease_token` is never in this answer.
         */
        get: operations["getAttempt"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/content": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The exam content of an attempt, without any answer.
         * @description Same shape as the content snapshot. It never carries answers, evidence, transcripts or keys. Audio times are on the play timeline; get audio links with `createMediaLinks` of the content API.
         */
        get: operations["getAttemptContent"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Move the attempt to the next step.
         * @description A step of the exam flow. Needs the lease. `sound_check_passed` and `audio_ready` record the two checks (a repeat changes nothing). `exam_started` needs both, starts the exam and sets the deadline. `audio_ended` moves `listening` to `review_2min` and shortens the deadline to the review time. `tab_hidden` and `tab_visible` only mark the tab (a hidden tab is given 90 seconds of silence before a signal loss instead of 30). The answer is the current `AttemptStatus` with `remaining_ms`. The same `seq` with the same `type` answers 200 with the current status and writes nothing twice; it needs no `Idempotency-Key`. The same `seq` with another `type` answers 409 EVENT_SEQ_CONFLICT. A step the state does not allow answers 409 INVALID_TRANSITION. A practice attempt takes only `tab_hidden` and `tab_visible` (they store nothing); the four exam steps answer 409 INVALID_TRANSITION.
         */
        post: operations["postAttemptEvent"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/heartbeat": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Heartbeat every 10 seconds while online.
         * @description Repeats by design, so it needs no `Idempotency-Key`. Gives the remaining time and the last audio position the server knows. On a practice attempt it only stores the audio position and the sign of life; it never starts an interruption.
         */
        post: operations["sendAttemptHeartbeat"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/leave": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * The learner leaves on purpose.
         * @description The clock keeps running and nothing is credited. The server does not require the `Idempotency-Key` here (the call is safe to repeat), because a closing tab sends it with `sendBeacon`, which cannot set headers. A leave on a submitted attempt answers 204 and changes nothing.
         */
        post: operations["leaveAttempt"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/claim": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Continue here: take the lease.
         * @description Gives a new `lease_token` to the caller. The old holder gets ATTEMPT_LEASE_LOST on its next call. A tab continues its `seq` from `version + 1`.
         */
        post: operations["claimAttempt"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/responses": {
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
         * Save answers in a batch.
         * @description Applies answer operations. Operations merge by question, so nothing is lost: for one question the operation with the highest `seq` wins whatever the arrival order. Two different `op_id` with the same `seq` for the same question: the first received wins and the second goes to `rejected` with `current`. The same `seq` on different questions is not a conflict. `version` is the highest `seq` stored for the attempt. An `op_id` already stored counts as applied again. An operation with a `client_ts` in the future is rejected FUTURE_TIMESTAMP. In a practice attempt, an operation for a question the server already revealed (`revealAttemptAnswers`) is rejected REVEALED with `current`. After the attempt is submitted the operations are stored aside, not graded, and the call answers 409 ALREADY_SUBMITTED.
         */
        patch: operations["saveAttemptResponses"];
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/annotations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Read highlights, notes and marks.
         * @description Needed after a reload and to recover from 412 ANNOTATIONS_OUTDATED.
         */
        get: operations["getAttemptAnnotations"];
        /**
         * Replace highlights, notes and marks.
         * @description The whole list is replaced. `version` is the version the client read; an older one answers 412 ANNOTATIONS_OUTDATED (read again with `getAttemptAnnotations`).
         */
        put: operations["putAttemptAnnotations"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/submit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Submit, or close by time.
         * @description Needs the lease. A repeat on an attempt already submitted answers 200 with the same body, whatever the key. For Listening the grade is made right after the submit is stored: `state` is `graded` when grading finished, and `submitted` when it is still waiting for the content service (the server grades it later on its own). `reason: timeout` counts as a timeout only in the last 3 seconds before the deadline or after it; earlier it is recorded as `user`. `reason: user` that arrives after the server closed the attempt by time answers 409 SECTION_LOCKED; the result exists.
         */
        post: operations["submitAttempt"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/result": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Result with answers and evidence.
         * @description Only after submission; before that 409 NOT_SUBMITTED, which is also the answer for an attempt that was closed
         *     before it started ("This attempt has no result"). If the attempt is submitted but not graded yet, the call
         *     tries to grade it once; when the keys are still not available it answers 503 UNAVAILABLE with `Retry-After`
         *     and the client asks again. No lease token is needed. Never cached.
         *     After the learner corrects an answer key, a newer grade can be added: `grade_version` rises and `regrade` says which
         *     correction did it and what the score was before.
         */
        get: operations["getAttemptResult"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/reveal": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Tell correct or wrong for answered questions of a practice attempt.
         * @description Practice attempts only, while the attempt is open. Needs the lease. `scope` is one question (`number`), one group (`position` of `question_groups`) or all questions. The answer lists every question of the scope: `answered: false` for a blank question (not revealed, not frozen), otherwise `answered: true` and `correct`. It never carries a key, an accepted answer, evidence or a transcript. A question that was revealed once keeps its stored value, and its answer can no longer be changed (a later op for it is rejected with `REVEALED`). The learner's `reveal` setting is a preference of the app: this call is always allowed. An exam attempt answers 403 NOT_IN_EXAM; a submitted one 409 ALREADY_SUBMITTED; when the content service cannot give the keys the answer is 503 with `Retry-After`.
         */
        post: operations["revealAttemptAnswers"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/attempts/{attempt_id}/retake": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Start a practice retake of a graded attempt.
         * @description Always creates a practice attempt from the stored content of the source attempt (same version). `scope: all` takes every question of the source (and its selection); `scope: wrong` takes the questions that were wrong or blank in the latest grade, with the whole of any group that may be answered in any order. The new attempt has flag `RETAKE` and `practice.retake_of`; a graded retake is left out of the band by the progress service. The source must be `graded` (409 NOT_GRADED). The same `Idempotency-Key` again returns the same attempt and token with 200. A source that is not the caller's answers 404.
         */
        post: operations["retakeAttempt"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/sync/attempts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Push unsent answers of several attempts.
         * @description Applies operations of the caller's own attempts by the same merge rules as `saveAttemptResponses`, with no `lease_token`: a tab that lost the lease pushes its unsent answers here. After submission the operations are stored aside, not graded, and the item says `already_submitted`. A foreign or unknown id is `not_found` in its item (never 403) and does not fail the other items.
         */
        post: operations["syncAttempts"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/attempts/{attempt_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * What an attempt is, for one learner.
         * @description For `learning` only (service token; any other service gets 403). Graded or not. An attempt that is not
         *     `user_id`'s answers 404. The body holds no answer and no key.
         */
        get: operations["getAttemptSummary"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/attempts/{attempt_id}/detail": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Every graded question of an attempt, for the error log.
         * @description For learning. Service token only. Lists every question the attempt covers (for a `GROUP_SELECTION` attempt only
         *     the chosen groups), right and wrong, in number order, from the stored grade and the stored snapshot; content is
         *     not asked. `type` is the slug of the question group (absent for attempts made before question groups existed).
         *     `grade_version` picks one grade; without it the newest. An attempt that is not `user_id`'s answers 404; an
         *     attempt with no grade, or without that `grade_version`, answers 409 NOT_GRADED. The body holds the learner's
         *     answers and the keys: it is never cached and never logged.
         */
        get: operations["getAttemptDetail"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/users/{user_id}/active-exam": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The exam this learner has open, if any.
         * @description For learning, to lock the transcript while an exam is open. Service token only. An exam attempt that is
         *     `created`, `sound_check`, `listening`, `review_2min` or `interrupted` (a paused one is still open) counts as
         *     open, unless its time has run out (deadline and grace passed; the clock task will close it) or it is a
         *     `created`/`sound_check` attempt whose device has been silent for over three hours. Practice mode never locks.
         *     A user with no open exam, or an unknown user, answers 200 with an empty body. Read-only. The answer holds no
         *     answer, key or lease.
         */
        get: operations["getActiveExam"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/history": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The caller's submitted and graded attempts, newest first.
         * @description F12-R08. Only the caller's attempts that were submitted, newest first by `(submitted_at, id)`. `raw`, `max`
         *     and `band` are null until the attempt is graded and come from the newest grade. A band is always an estimate.
         *     No answer and no key. To filter by a label, ask content for the tests of the label and send their ids as
         *     `test_id`. A malformed filter, cursor or range answers 422.
         */
        get: operations["listHistory"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/audit/practice": {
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
        get: operations["listPracticeAudit"];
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
        /**
         * @description Where the test of the attempt came from. Absent or null for older attempts.
         * @enum {string}
         */
        SourceKind: "official" | "practice" | "user_upload" | "ai_made";
        HistoryPage: {
            items: components["schemas"]["HistoryEntry"][];
            next_cursor: string | null;
        };
        /** @description One submitted attempt. It never carries an answer or a key. */
        HistoryEntry: {
            /** Format: uuid */
            attempt_id: string;
            /** @enum {string} */
            skill: "listening" | "reading" | "writing" | "speaking";
            mode: components["schemas"]["AttemptMode"];
            state: components["schemas"]["AttemptState"];
            /** Format: uuid */
            test_id: string;
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            version_id: string;
            /** Format: date-time */
            submitted_at: string;
            raw: number | null;
            max: number | null;
            /** @description Estimated band; null while ungraded or when the grade has none. */
            band: number | null;
            flags: components["schemas"]["AttemptFlag"][];
            source_kind: components["schemas"]["SourceKind"] | null;
        };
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
         * @description The client shows "Other" for a value it does not know (Reading states come later). `practicing` is the open state of a practice attempt.
         * @enum {string}
         */
        AttemptState: "created" | "sound_check" | "listening" | "review_2min" | "submitted" | "graded" | "interrupted" | "expired" | "practicing";
        /** @enum {string} */
        AttemptMode: "exam" | "practice";
        /**
         * @description The client shows "Other" for an unknown value. `RETAKE` marks a practice attempt made from an earlier graded one; `GROUP_SELECTION` marks a practice attempt of chosen question groups (no band); `AI_ANSWER_KEY` marks a grade where some key was proposed by an AI and not yet reviewed (those questions make no error entry until the key is reviewed).
         * @enum {string}
         */
        AttemptFlag: "INTERRUPTED" | "INTERRUPT_LIMIT_EXCEEDED" | "TIMED_OUT" | "INCOMPLETE_TEST" | "RETAKE" | "GROUP_SELECTION" | "AI_ANSWER_KEY";
        Lease: {
            device_name: string;
            /** Format: date-time */
            claimed_at: string;
            /** Format: date-time */
            last_seen_at: string;
            /** @description True after 60 seconds without a beat; only a hint. */
            possibly_gone: boolean;
        };
        /** @description Status of an attempt. It never carries `lease_token`. */
        AttemptStatus: {
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            version_id: string;
            state: components["schemas"]["AttemptState"];
            mode: components["schemas"]["AttemptMode"];
            /** Format: date-time */
            server_time: string;
            /**
             * Format: int32
             * @description Omitted until the clock runs. For a practice attempt it is the soft clock (never closes anything) and is omitted when there is no timer.
             */
            remaining_ms?: number;
            /**
             * Format: int32
             * @description Last audio position the server knows, so playback resumes where it stopped.
             */
            audio_pos_ms?: number;
            /** Format: date-time */
            submitted_at?: string;
            lease: components["schemas"]["Lease"];
            interruptions: {
                count: number;
                /** Format: int32 */
                total_ms: number;
            };
            flags: components["schemas"]["AttemptFlag"][];
            practice?: components["schemas"]["PracticeInfo"];
        };
        AttemptAudio: {
            part: number;
            /** Format: uuid */
            media_id: string;
            /**
             * Format: int32
             * @description Play timeline: what the learner hears.
             */
            duration_ms: number;
            sha256: string;
            /** @description How the part is played when the owner cut it or added silence (same items as `PlaybackPlan.segments` of the content API). Absent means one piece of `duration_ms`. */
            segments?: {
                /** @enum {string} */
                kind: "audio" | "silence";
                /**
                 * Format: int32
                 * @description Audio only.
                 */
                source_start_ms?: number;
                /**
                 * Format: int32
                 * @description Audio only.
                 */
                source_end_ms?: number;
                /**
                 * Format: int32
                 * @description Play timeline.
                 */
                play_start_ms: number;
                /**
                 * Format: int32
                 * @description Length on the play timeline.
                 */
                duration_ms: number;
            }[];
        };
        /** @description Exam rules only (replay, review time, interruption limits). Never answers. */
        AttemptRules: {
            replay?: boolean;
            /** Format: int32 */
            review_ms?: number;
            interrupt_limit?: {
                count: number;
                /** Format: int32 */
                total_ms: number;
            };
        };
        AttemptCreated: components["schemas"]["AttemptStatus"] & {
            lease_token: components["schemas"]["LeaseToken"];
            audio: components["schemas"]["AttemptAudio"][];
            rules: components["schemas"]["AttemptRules"];
        };
        /** @description Opaque. Tied to one tab. Changes only when the learner presses Continue here. */
        LeaseToken: string;
        ChoiceOption: {
            letter: string;
            text: string;
        };
        QuestionGroup: {
            position: number;
            part: number;
            type: string;
            first_question: number;
            last_question: number;
            instruction: string;
            shared_text?: string;
            options?: components["schemas"]["ChoiceOption"][];
        };
        /** @description Same shapes as `Snapshot` of the content API. It never carries answers, accepted sets, evidence, transcripts, word data, explanations or keys. Audio times are on the play timeline. */
        AttemptContent: {
            /** Format: uuid */
            attempt_id: string;
            /** Format: uuid */
            version_id: string;
            /** Format: uuid */
            section_id: string;
            /** @enum {string} */
            skill: "listening" | "reading" | "writing" | "speaking";
            parts: {
                part: number;
                title?: string;
            }[];
            audio: {
                part: number;
                /** Format: uuid */
                media_id: string;
                /**
                 * Format: int32
                 * @description Play timeline: what the learner hears.
                 */
                duration_ms: number;
                sha256: string;
                /** @description How the part is played when the owner cut it or added silence (same items as `PlaybackPlan.segments` of the content API). Absent means one piece of `duration_ms`. */
                segments?: {
                    /** @enum {string} */
                    kind: "audio" | "silence";
                    /**
                     * Format: int32
                     * @description Audio only.
                     */
                    source_start_ms?: number;
                    /**
                     * Format: int32
                     * @description Audio only.
                     */
                    source_end_ms?: number;
                    /**
                     * Format: int32
                     * @description Play timeline.
                     */
                    play_start_ms: number;
                    /**
                     * Format: int32
                     * @description Length on the play timeline.
                     */
                    duration_ms: number;
                }[];
            }[];
            /** @description Layout of the question groups (instruction, shared text, choices). Printed question text, never a key. */
            question_groups?: components["schemas"]["QuestionGroup"][];
            questions: {
                /** Format: uuid */
                id: string;
                number: number;
                part: number;
                question_type: string;
                prompt: string;
                word_limit?: {
                    words: number;
                    numbers: number;
                };
                /** @description Exam-safe part of a question group. The accepted set of the group is never in the snapshot; read it with the internal answers call. */
                group?: {
                    /** Format: uuid */
                    id: string;
                    questions: number[];
                    /** @enum {string} */
                    order?: "any" | "fixed";
                };
                /** @description The `position` of the question group this question belongs to. */
                question_group?: number;
                options?: components["schemas"]["ChoiceOption"][];
            }[];
            /** @description Exam rules only (replay, review time, interruption limits). Never answers. */
            rules?: {
                replay?: boolean;
                /** Format: int32 */
                review_ms?: number;
                interrupt_limit?: {
                    count: number;
                    /** Format: int32 */
                    total_ms: number;
                };
            };
        };
        CreateAttemptRequest: {
            mode: components["schemas"]["AttemptMode"];
            target: {
                /** @enum {string} */
                type: "section";
                /** Format: uuid */
                id: string;
            } | {
                /** @enum {string} */
                type: "question_groups";
                /** Format: uuid */
                id: string;
                positions: number[];
            };
            options: components["schemas"]["AttemptOptions"];
        };
        AttemptOptions: {
            device_name: string;
            /**
             * Format: int32
             * @description Soft clock of a practice attempt. It never closes the attempt. Only for a practice attempt.
             */
            timer_ms?: number;
            reveal?: components["schemas"]["RevealPolicy"];
        };
        /**
         * @description When the app shows correct or wrong. The learner's preference; the server stores it and still answers every reveal call on an open practice attempt. Default after_group. Only for a practice attempt.
         * @enum {string}
         */
        RevealPolicy: "after_group" | "after_question" | "at_end";
        PracticeSelection: {
            /** @enum {string} */
            type: "question_groups";
            positions: number[];
        } | {
            /** @enum {string} */
            type: "retake_wrong";
            numbers: number[];
        };
        RevealedQuestion: {
            /** Format: uuid */
            question_id: string;
            number: number;
            answered: boolean;
            /** @description Present only when `answered` is true. Never the key or an accepted answer. */
            correct?: boolean;
        };
        /** @description Present only for a practice attempt. `timer_ms`, `selection` and `retake_of` are omitted when there is none. */
        PracticeInfo: {
            reveal: components["schemas"]["RevealPolicy"];
            /** Format: int32 */
            timer_ms?: number;
            selection?: components["schemas"]["PracticeSelection"];
            /** Format: uuid */
            retake_of?: string;
            /** @description Every question the server already told correct or wrong for. They are frozen: a later answer for one is rejected with REVEALED. */
            revealed: components["schemas"]["RevealedQuestion"][];
        };
        RevealRequest: {
            lease_token: components["schemas"]["LeaseToken"];
            scope: {
                /** @enum {string} */
                type: "question";
                number: number;
            } | {
                /** @enum {string} */
                type: "group";
                position: number;
            } | {
                /** @enum {string} */
                type: "all";
            };
        };
        RevealResult: {
            revealed: components["schemas"]["RevealedQuestion"][];
        };
        RetakeRequest: {
            /** @enum {string} */
            scope: "all" | "wrong";
            options: {
                device_name: string;
                /** Format: int32 */
                timer_ms?: number;
                reveal?: components["schemas"]["RevealPolicy"];
            };
        };
        AttemptEventRequest: {
            lease_token: components["schemas"]["LeaseToken"];
            /** @enum {string} */
            type: "sound_check_passed" | "audio_ready" | "exam_started" | "audio_ended" | "tab_hidden" | "tab_visible";
            /** Format: date-time */
            client_ts: string;
            /**
             * Format: int32
             * @description Per attempt.
             */
            seq: number;
        };
        HeartbeatRequest: {
            lease_token: components["schemas"]["LeaseToken"];
            /** Format: int32 */
            audio_pos_ms?: number;
        };
        HeartbeatResult: {
            state: components["schemas"]["AttemptState"];
            /** Format: date-time */
            server_time: string;
            /** Format: int32 */
            remaining_ms?: number;
            /**
             * Format: int32
             * @description The last audio position the server knows, so playback resumes after an interruption.
             */
            audio_pos_ms?: number;
            flags?: components["schemas"]["AttemptFlag"][];
            interruptions?: {
                count: number;
                /** Format: int32 */
                total_ms: number;
            };
        };
        LeaseRequest: {
            lease_token: components["schemas"]["LeaseToken"];
        };
        ClaimRequest: {
            device_name: string;
        };
        /** @description A string, a list of strings (for choose-two), or null when the answer was cleared. */
        ResponseValue: string | string[] | null;
        ResponseOp: {
            /** Format: uuid */
            op_id: string;
            /** Format: int32 */
            seq: number;
            /** Format: uuid */
            question_id: string;
            value: components["schemas"]["ResponseValue"];
            /** Format: date-time */
            client_ts: string;
        };
        CurrentResponse: {
            /** Format: uuid */
            question_id: string;
            value: components["schemas"]["ResponseValue"];
            /** Format: int32 */
            seq: number;
        };
        RejectedOp: {
            /** Format: uuid */
            op_id: string;
            /** @enum {string} */
            reason: "STALE" | "SEQ_CONFLICT" | "FUTURE_TIMESTAMP" | "UNKNOWN_QUESTION" | "INVALID_VALUE" | "REVEALED";
            current?: components["schemas"]["CurrentResponse"];
        };
        SaveRequest: {
            lease_token: components["schemas"]["LeaseToken"];
            ops: components["schemas"]["ResponseOp"][];
        };
        SaveResult: {
            applied: string[];
            rejected: components["schemas"]["RejectedOp"][];
            /** Format: int32 */
            version: number;
        };
        /** @description `mark` is the review flag of a question. */
        Annotation: {
            /** Format: uuid */
            id: string;
            /** @enum {string} */
            kind: "highlight" | "note" | "mark";
            /** Format: uuid */
            question_id: string;
            /** @description Character offset in the prompt (highlight). */
            start?: number;
            end?: number;
            /** @description Text of a note. */
            text?: string;
        };
        Annotations: {
            items: components["schemas"]["Annotation"][];
            version: number;
        };
        PutAnnotationsRequest: {
            lease_token: components["schemas"]["LeaseToken"];
            version: number;
            items: components["schemas"]["Annotation"][];
        };
        AttemptClaimed: {
            lease_token: components["schemas"]["LeaseToken"];
            state: components["schemas"]["AttemptState"];
            /** Format: date-time */
            server_time: string;
            /** Format: int32 */
            remaining_ms?: number;
            /** Format: int32 */
            version: number;
            responses: components["schemas"]["CurrentResponse"][];
            annotations: components["schemas"]["Annotations"];
            practice?: components["schemas"]["PracticeInfo"];
        };
        SubmitRequest: {
            lease_token: components["schemas"]["LeaseToken"];
            /** @enum {string} */
            reason: "user" | "timeout";
            final_ops?: components["schemas"]["ResponseOp"][];
        };
        SubmitResult: {
            /** Format: uuid */
            attempt_id: string;
            state: components["schemas"]["AttemptState"];
            /** Format: date-time */
            submitted_at: string;
            /** @enum {string} */
            reason: "user" | "timeout";
            /** @description For Writing and Speaking later. */
            submission_ids?: string[];
        };
        ResultQuestion: {
            /** Format: uuid */
            question_id: string;
            number: number;
            part: number;
            given: components["schemas"]["ResponseValue"];
            correct: boolean;
            accepted: string[];
            /**
             * @description Only when `correct` is false.
             * @enum {string}
             */
            reason?: "SPELLING" | "WORD_LIMIT" | "WRONG" | "EMPTY";
            evidence?: {
                text: string;
                /**
                 * Format: int32
                 * @description Play timeline: what the learner hears. Both times or none.
                 */
                start_ms?: number;
                /** Format: int32 */
                end_ms?: number;
            };
            /** @description For "in either order" groups. */
            group?: {
                /** Format: uuid */
                id: string;
                questions: number[];
                accepted_set: string[];
                /** @enum {string} */
                order: "any" | "fixed";
            };
        };
        /** @description No `band` when the test is incomplete (INCOMPLETE_TEST) or has no band table: only the number of right answers. A band is always an estimate. Evidence times are on the play timeline. */
        AttemptResult: {
            /** Format: uuid */
            attempt_id: string;
            state: components["schemas"]["AttemptState"];
            raw: number;
            max: number;
            band?: number;
            band_table_version?: number;
            /**
             * @description Present exactly when `band` is.
             * @enum {boolean}
             */
            band_estimate?: true;
            /**
             * @description Present when the score is under the lowest row of the band table; there is no `band` then.
             * @enum {string}
             */
            band_note?: "BELOW_4";
            flags: components["schemas"]["AttemptFlag"][];
            grade_version: number;
            questions: components["schemas"]["ResultQuestion"][];
            /**
             * @description Single words the learner highlighted in the question text during the exam, trimmed of punctuation,
             *     repeats removed ignoring case, in order of first appearance. Phrases are not listed. Absent when there is none.
             */
            highlighted_words?: string[];
            regrade?: components["schemas"]["AttemptRegrade"];
        };
        /**
         * @description Present only when the newest grade of the attempt was made again because the learner corrected an answer key.
         *     `previous` is the grade just before this one; all older grades are kept.
         * @example {
         *       "correction_id": "0192fa11-5b3c-7a40-9c21-4d6e7f8a9b02",
         *       "regraded_at": "2026-12-17T09:30:00Z",
         *       "previous": {
         *         "grade_version": 1,
         *         "raw": 22,
         *         "max": 40,
         *         "band": 5.5
         *       }
         *     }
         */
        AttemptRegrade: {
            /**
             * Format: uuid
             * @description The correction that caused this grade; the same id travels in `practice.attempt.regraded.v1`.
             */
            correction_id: string;
            /** Format: date-time */
            regraded_at: string;
            previous: {
                grade_version: number;
                raw: number;
                max: number;
                /** @description Absent when the previous grade had no band. */
                band?: number;
            };
        };
        AttemptSummary: {
            /** Format: uuid */
            attempt_id: string;
            /** @enum {string} */
            mode: "exam" | "practice";
            skill: string;
            state: string;
            /** Format: uuid */
            section_id: string;
        };
        ActiveExam: {
            /**
             * Format: uuid
             * @description The open exam attempt; null when there is none.
             */
            attempt_id: string | null;
            /** @description The sections the open exam covers (empty when there is none). */
            section_ids: string[];
            /** Format: date-time */
            server_time: string;
        };
        /** @description The graded questions of an attempt, for the error log. Holds answers and keys; never logged. */
        AttemptDetail: {
            /** Format: uuid */
            attempt_id: string;
            /** Format: uuid */
            user_id: string;
            /** @enum {string} */
            skill: "listening" | "reading" | "writing" | "speaking";
            mode: components["schemas"]["AttemptMode"];
            state: components["schemas"]["AttemptState"];
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            test_id: string;
            /** Format: uuid */
            version_id: string;
            grade_version: number;
            /**
             * Format: date-time
             * @description When this grade was made (UTC).
             */
            graded_at: string;
            /**
             * Format: date-time
             * @description When the attempt was submitted (UTC).
             */
            submitted_at?: string;
            /** @description Questions that could be scored in this grade. */
            max?: number;
            /** @description Estimated band of this grade. Absent when there is none. */
            band?: number;
            /** @description Open string. `BELOW_4` when the score is under the lowest row of the band table. */
            band_note?: string;
            /** @description The band table version the band came from. */
            band_table_version?: number;
            source_kind?: components["schemas"]["SourceKind"];
            /**
             * @description Trust of the test the attempt was made from. Absent for older attempts.
             * @enum {string}
             */
            trust?: "official" | "recalled" | "unverified";
            /** @description The flags of this grade. */
            flags: components["schemas"]["AttemptFlag"][];
            /** @description Every question the attempt covers, in number order. */
            questions: components["schemas"]["DetailQuestion"][];
        };
        DetailQuestion: {
            /** Format: uuid */
            question_id: string;
            number: number;
            part: number;
            /** @description Slug of the question group's type, from the snapshot. Absent when the snapshot has no groups. */
            type?: string;
            /** @description Topic label of the question's part, from the snapshot. Absent when none. */
            topic?: string;
            correct: boolean;
            given: components["schemas"]["ResponseValue"];
            accepted: string[];
            evidence?: {
                text: string;
                /**
                 * Format: int32
                 * @description Play timeline: what the learner hears. Both times or none.
                 */
                start_ms?: number;
                /** Format: int32 */
                end_ms?: number;
            };
            /** @description For "in either order" groups. */
            group?: {
                /** Format: uuid */
                id: string;
                questions: number[];
                /** @enum {string} */
                order: "any" | "fixed";
            };
        };
        SyncRequest: {
            items: {
                /** Format: uuid */
                attempt_id: string;
                ops: components["schemas"]["ResponseOp"][];
            }[];
        };
        SyncResult: {
            items: {
                /** Format: uuid */
                attempt_id: string;
                /** @enum {string} */
                status: "ok" | "already_submitted" | "not_found";
                applied: string[];
                rejected: components["schemas"]["RejectedOp"][];
                /** Format: int32 */
                version?: number;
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
        /** @description The caller may not do this (code FORBIDDEN). */
        Forbidden: {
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
    };
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    practiceHealth: {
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
    createAttempt: {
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
                "application/json": components["schemas"]["CreateAttemptRequest"];
            };
        };
        responses: {
            /** @description The same key was sent again: the same attempt and the same token. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
                     *       "state": "sound_check",
                     *       "mode": "exam",
                     *       "server_time": "2026-11-24T02:07:30Z",
                     *       "remaining_ms": 1964000,
                     *       "audio_pos_ms": 412000,
                     *       "lease": {
                     *         "device_name": "Chrome",
                     *         "claimed_at": "2026-11-24T02:00:00Z",
                     *         "last_seen_at": "2026-11-24T02:07:25Z",
                     *         "possibly_gone": false
                     *       },
                     *       "interruptions": {
                     *         "count": 0,
                     *         "total_ms": 0
                     *       },
                     *       "flags": [],
                     *       "lease_token": "ls_8Kd93mQzV2xLp0aT",
                     *       "audio": [
                     *         {
                     *           "part": 1,
                     *           "media_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e04",
                     *           "duration_ms": 421000,
                     *           "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                     *         }
                     *       ],
                     *       "rules": {
                     *         "replay": false,
                     *         "review_ms": 120000,
                     *         "interrupt_limit": {
                     *           "count": 2,
                     *           "total_ms": 600000
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptCreated"];
                };
            };
            /** @description The attempt was created. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
                     *       "state": "sound_check",
                     *       "mode": "exam",
                     *       "server_time": "2026-11-24T02:07:30Z",
                     *       "remaining_ms": 1964000,
                     *       "audio_pos_ms": 412000,
                     *       "lease": {
                     *         "device_name": "Chrome",
                     *         "claimed_at": "2026-11-24T02:00:00Z",
                     *         "last_seen_at": "2026-11-24T02:07:25Z",
                     *         "possibly_gone": false
                     *       },
                     *       "interruptions": {
                     *         "count": 0,
                     *         "total_ms": 0
                     *       },
                     *       "flags": [],
                     *       "lease_token": "ls_8Kd93mQzV2xLp0aT",
                     *       "audio": [
                     *         {
                     *           "part": 1,
                     *           "media_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e04",
                     *           "duration_ms": 421000,
                     *           "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                     *         }
                     *       ],
                     *       "rules": {
                     *         "replay": false,
                     *         "review_ms": 120000,
                     *         "interrupt_limit": {
                     *           "count": 2,
                     *           "total_ms": 600000
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptCreated"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The caller already has an open attempt; `attempt_id` is that attempt (code ACTIVE_ATTEMPT_EXISTS). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"] & {
                        /** Format: uuid */
                        attempt_id: string;
                    };
                };
            };
            /** @description The test was withdrawn (code TEST_WITHDRAWN). */
            410: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid or the section cannot be taken as an exam (codes VALIDATION_FAILED, EXAM_NOT_ALLOWED, NOT_ALLOWED_IN_EXAM). */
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
    getAttempt: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The current status. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
                     *       "state": "listening",
                     *       "mode": "exam",
                     *       "server_time": "2026-11-24T02:07:30Z",
                     *       "remaining_ms": 1964000,
                     *       "audio_pos_ms": 412000,
                     *       "lease": {
                     *         "device_name": "Chrome",
                     *         "claimed_at": "2026-11-24T02:00:00Z",
                     *         "last_seen_at": "2026-11-24T02:07:25Z",
                     *         "possibly_gone": false
                     *       },
                     *       "interruptions": {
                     *         "count": 0,
                     *         "total_ms": 0
                     *       },
                     *       "flags": []
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptStatus"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getAttemptContent: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The questions of the attempt. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "attempt_id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e03",
                     *       "skill": "listening",
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "title": "Part 1"
                     *         }
                     *       ],
                     *       "audio": [
                     *         {
                     *           "part": 1,
                     *           "media_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e04",
                     *           "duration_ms": 421000,
                     *           "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                     *         }
                     *       ],
                     *       "questions": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                     *           "number": 12,
                     *           "part": 1,
                     *           "question_type": "form_completion",
                     *           "prompt": "Name of the museum: the City ____",
                     *           "word_limit": {
                     *             "words": 1,
                     *             "numbers": 0
                     *           }
                     *         }
                     *       ],
                     *       "rules": {
                     *         "replay": false,
                     *         "review_ms": 120000,
                     *         "interrupt_limit": {
                     *           "count": 2,
                     *           "total_ms": 600000
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptContent"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The test was withdrawn (code TEST_WITHDRAWN). */
            410: {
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
    postAttemptEvent: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "lease_token": "ls_8Kd93mQzV2xLp0aT",
                 *       "type": "exam_started",
                 *       "client_ts": "2026-11-24T02:03:00Z",
                 *       "seq": 3
                 *     }
                 */
                "application/json": components["schemas"]["AttemptEventRequest"];
            };
        };
        responses: {
            /** @description The status after the step. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
                     *       "state": "listening",
                     *       "mode": "exam",
                     *       "server_time": "2026-11-24T02:07:30Z",
                     *       "remaining_ms": 1964000,
                     *       "audio_pos_ms": 412000,
                     *       "lease": {
                     *         "device_name": "Chrome",
                     *         "claimed_at": "2026-11-24T02:00:00Z",
                     *         "last_seen_at": "2026-11-24T02:07:25Z",
                     *         "possibly_gone": false
                     *       },
                     *       "interruptions": {
                     *         "count": 0,
                     *         "total_ms": 0
                     *       },
                     *       "flags": []
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptStatus"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The step cannot be taken (codes INVALID_TRANSITION, EVENT_SEQ_CONFLICT, ATTEMPT_LEASE_LOST, ALREADY_SUBMITTED). */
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
    sendAttemptHeartbeat: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "lease_token": "ls_8Kd93mQzV2xLp0aT",
                 *       "audio_pos_ms": 412000
                 *     }
                 */
                "application/json": components["schemas"]["HeartbeatRequest"];
            };
        };
        responses: {
            /** @description The clock after the beat. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "state": "listening",
                     *       "server_time": "2026-11-24T02:07:30Z",
                     *       "remaining_ms": 1964000
                     *     }
                     */
                    "application/json": components["schemas"]["HeartbeatResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The lease is lost or the attempt is submitted (codes ATTEMPT_LEASE_LOST, ALREADY_SUBMITTED). */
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
    leaveAttempt: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "lease_token": "ls_8Kd93mQzV2xLp0aT"
                 *     }
                 */
                "application/json": components["schemas"]["LeaseRequest"];
            };
        };
        responses: {
            /** @description Noted. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The lease belongs to another tab or device; the client turns read-only, keeps unsent answers and pushes them with `syncAttempts` (code ATTEMPT_LEASE_LOST). */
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
    claimAttempt: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "device_name": "Safari on iPad"
                 *     }
                 */
                "application/json": components["schemas"]["ClaimRequest"];
            };
        };
        responses: {
            /** @description The new lease and the newest answers. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "lease_token": "ls_Zp41nB7cQe9sYw2Hk",
                     *       "state": "listening",
                     *       "server_time": "2026-11-24T02:09:00Z",
                     *       "remaining_ms": 1894000,
                     *       "version": 42,
                     *       "responses": [
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                     *           "value": "library",
                     *           "seq": 41
                     *         },
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e15",
                     *           "value": [
                     *             "B"
                     *           ],
                     *           "seq": 42
                     *         }
                     *       ],
                     *       "annotations": {
                     *         "items": [
                     *           {
                     *             "id": "0192fb00-2222-7000-8000-000000000001",
                     *             "kind": "highlight",
                     *             "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                     *             "start": 4,
                     *             "end": 19
                     *           }
                     *         ],
                     *         "version": 3
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptClaimed"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The attempt is already submitted (code ALREADY_SUBMITTED). */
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
    saveAttemptResponses: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "lease_token": "ls_8Kd93mQzV2xLp0aT",
                 *       "ops": [
                 *         {
                 *           "op_id": "0192fa00-1111-7000-8000-000000000001",
                 *           "seq": 41,
                 *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                 *           "value": "library",
                 *           "client_ts": "2026-11-24T02:07:11Z"
                 *         },
                 *         {
                 *           "op_id": "0192fa00-1111-7000-8000-000000000002",
                 *           "seq": 42,
                 *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e15",
                 *           "value": [
                 *             "B"
                 *           ],
                 *           "client_ts": "2026-11-24T02:08:02Z"
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["SaveRequest"];
            };
        };
        responses: {
            /** @description Which operations were applied. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "applied": [
                     *         "0192fa00-1111-7000-8000-000000000001",
                     *         "0192fa00-1111-7000-8000-000000000002"
                     *       ],
                     *       "rejected": [],
                     *       "version": 42
                     *     }
                     */
                    "application/json": components["schemas"]["SaveResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The lease is lost or the attempt is submitted (codes ATTEMPT_LEASE_LOST, ALREADY_SUBMITTED). */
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
    getAttemptAnnotations: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The current list and its version. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "0192fb00-2222-7000-8000-000000000001",
                     *           "kind": "highlight",
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                     *           "start": 4,
                     *           "end": 19
                     *         }
                     *       ],
                     *       "version": 3
                     *     }
                     */
                    "application/json": components["schemas"]["Annotations"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    putAttemptAnnotations: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "lease_token": "ls_8Kd93mQzV2xLp0aT",
                 *       "version": 3,
                 *       "items": [
                 *         {
                 *           "id": "0192fb00-2222-7000-8000-000000000001",
                 *           "kind": "highlight",
                 *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                 *           "start": 4,
                 *           "end": 19
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["PutAnnotationsRequest"];
            };
        };
        responses: {
            /** @description The saved list. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "0192fb00-2222-7000-8000-000000000001",
                     *           "kind": "highlight",
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                     *           "start": 4,
                     *           "end": 19
                     *         }
                     *       ],
                     *       "version": 4
                     *     }
                     */
                    "application/json": components["schemas"]["Annotations"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The lease is lost or the attempt is submitted (codes ATTEMPT_LEASE_LOST, ALREADY_SUBMITTED). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The list changed since the client read it (code ANNOTATIONS_OUTDATED). */
            412: {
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
    submitAttempt: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "lease_token": "ls_8Kd93mQzV2xLp0aT",
                 *       "reason": "user",
                 *       "final_ops": [
                 *         {
                 *           "op_id": "0192fa00-1111-7000-8000-000000000001",
                 *           "seq": 41,
                 *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                 *           "value": "library",
                 *           "client_ts": "2026-11-24T02:07:11Z"
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["SubmitRequest"];
            };
        };
        responses: {
            /** @description The attempt is submitted. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "attempt_id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "state": "graded",
                     *       "submitted_at": "2026-11-24T02:40:12Z",
                     *       "reason": "user"
                     *     }
                     */
                    "application/json": components["schemas"]["SubmitResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The attempt cannot be submitted now (codes SECTION_LOCKED, INVALID_TRANSITION, ATTEMPT_LEASE_LOST). */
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
    getAttemptResult: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The graded result. */
            200: {
                headers: {
                    /** @description Always `private, no-store`. */
                    "Cache-Control"?: "private, no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "attempt_id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "state": "graded",
                     *       "raw": 22,
                     *       "max": 40,
                     *       "band": 5,
                     *       "band_table_version": 3,
                     *       "band_estimate": true,
                     *       "flags": [
                     *         "INTERRUPTED"
                     *       ],
                     *       "grade_version": 1,
                     *       "questions": [
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                     *           "number": 12,
                     *           "part": 1,
                     *           "given": "libary",
                     *           "correct": false,
                     *           "reason": "SPELLING",
                     *           "accepted": [
                     *             "library"
                     *           ],
                     *           "evidence": {
                     *             "text": "The City Library is open to everyone.",
                     *             "start_ms": 184200,
                     *             "end_ms": 188900
                     *           }
                     *         }
                     *       ],
                     *       "highlighted_words": [
                     *         "curator"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptResult"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The attempt is not submitted yet, or has no result (code NOT_SUBMITTED). */
            409: {
                headers: {
                    /** @description Always `private, no-store`. */
                    "Cache-Control"?: "private, no-store";
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            /** @description The result is being prepared (code UNAVAILABLE). Ask again after `Retry-After`. */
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
    revealAttemptAnswers: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "lease_token": "ls_8Kd93mQzV2xLp0aT",
                 *       "scope": {
                 *         "type": "group",
                 *         "position": 1
                 *       }
                 *     }
                 */
                "application/json": components["schemas"]["RevealRequest"];
            };
        };
        responses: {
            /** @description Correct or wrong for every question of the scope. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "revealed": [
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                     *           "number": 1,
                     *           "answered": true,
                     *           "correct": true
                     *         },
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e13",
                     *           "number": 2,
                     *           "answered": true,
                     *           "correct": false
                     *         },
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e14",
                     *           "number": 3,
                     *           "answered": false
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["RevealResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The attempt is an exam attempt (code NOT_IN_EXAM). */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            404: components["responses"]["NotFound"];
            /** @description The lease belongs to another tab, or the attempt was submitted (codes ATTEMPT_LEASE_LOST, ALREADY_SUBMITTED). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The scope names a question or group the attempt does not have (code VALIDATION_FAILED, field error UNKNOWN_SCOPE). */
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
            /** @description The content service cannot give the keys now (code UNAVAILABLE). Ask again after `Retry-After`. Nothing was stored. */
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
    retakeAttempt: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The attempt; one that is not the caller's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "scope": "wrong",
                 *       "options": {
                 *         "device_name": "Chrome",
                 *         "reveal": "after_group"
                 *       }
                 *     }
                 */
                "application/json": components["schemas"]["RetakeRequest"];
            };
        };
        responses: {
            /** @description The same key was sent again: the same attempt and the same token. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192fa00-7c3e-7b52-9a10-3d5e8f1a2b09",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
                     *       "state": "practicing",
                     *       "mode": "practice",
                     *       "server_time": "2026-11-24T03:00:00Z",
                     *       "lease": {
                     *         "device_name": "Chrome",
                     *         "claimed_at": "2026-11-24T03:00:00Z",
                     *         "last_seen_at": "2026-11-24T03:00:00Z",
                     *         "possibly_gone": false
                     *       },
                     *       "interruptions": {
                     *         "count": 0,
                     *         "total_ms": 0
                     *       },
                     *       "flags": [
                     *         "RETAKE"
                     *       ],
                     *       "lease_token": "ls_Qm81xTz4Ww0aKd3N",
                     *       "audio": [
                     *         {
                     *           "part": 1,
                     *           "media_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e04",
                     *           "duration_ms": 421000,
                     *           "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                     *         }
                     *       ],
                     *       "rules": {
                     *         "replay": false,
                     *         "review_ms": 120000,
                     *         "interrupt_limit": {
                     *           "count": 2,
                     *           "total_ms": 600000
                     *         }
                     *       },
                     *       "practice": {
                     *         "reveal": "after_group",
                     *         "selection": {
                     *           "type": "retake_wrong",
                     *           "numbers": [
                     *             2,
                     *             7
                     *           ]
                     *         },
                     *         "retake_of": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *         "revealed": []
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptCreated"];
                };
            };
            /** @description The retake was created. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192fa00-7c3e-7b52-9a10-3d5e8f1a2b09",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e02",
                     *       "state": "practicing",
                     *       "mode": "practice",
                     *       "server_time": "2026-11-24T03:00:00Z",
                     *       "lease": {
                     *         "device_name": "Chrome",
                     *         "claimed_at": "2026-11-24T03:00:00Z",
                     *         "last_seen_at": "2026-11-24T03:00:00Z",
                     *         "possibly_gone": false
                     *       },
                     *       "interruptions": {
                     *         "count": 0,
                     *         "total_ms": 0
                     *       },
                     *       "flags": [
                     *         "RETAKE"
                     *       ],
                     *       "lease_token": "ls_Qm81xTz4Ww0aKd3N",
                     *       "audio": [
                     *         {
                     *           "part": 1,
                     *           "media_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e04",
                     *           "duration_ms": 421000,
                     *           "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                     *         }
                     *       ],
                     *       "rules": {
                     *         "replay": false,
                     *         "review_ms": 120000,
                     *         "interrupt_limit": {
                     *           "count": 2,
                     *           "total_ms": 600000
                     *         }
                     *       },
                     *       "practice": {
                     *         "reveal": "after_group",
                     *         "selection": {
                     *           "type": "retake_wrong",
                     *           "numbers": [
                     *             2,
                     *             7
                     *           ]
                     *         },
                     *         "retake_of": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *         "revealed": []
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptCreated"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The source attempt is not graded yet (code NOT_GRADED). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The test was withdrawn (code TEST_WITHDRAWN). */
            410: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A field is invalid, or no question was wrong (codes VALIDATION_FAILED, NOTHING_TO_RETAKE). */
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
    syncAttempts: {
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
                 *           "attempt_id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                 *           "ops": [
                 *             {
                 *               "op_id": "0192fa00-1111-7000-8000-000000000001",
                 *               "seq": 41,
                 *               "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                 *               "value": "library",
                 *               "client_ts": "2026-11-24T02:07:11Z"
                 *             },
                 *             {
                 *               "op_id": "0192fa00-1111-7000-8000-000000000002",
                 *               "seq": 42,
                 *               "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e15",
                 *               "value": [
                 *                 "B"
                 *               ],
                 *               "client_ts": "2026-11-24T02:08:02Z"
                 *             }
                 *           ]
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["SyncRequest"];
            };
        };
        responses: {
            /** @description One result for each item. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "attempt_id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *           "status": "ok",
                     *           "applied": [
                     *             "0192fa00-1111-7000-8000-000000000001",
                     *             "0192fa00-1111-7000-8000-000000000002"
                     *           ],
                     *           "rejected": [],
                     *           "version": 42
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SyncResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getAttemptSummary: {
        parameters: {
            query: {
                /** @description The learner who asks. */
                user_id: string;
            };
            header?: never;
            path: {
                /** @description The attempt; one that is not the user's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The attempt. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "attempt_id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "mode": "practice",
                     *       "skill": "listening",
                     *       "state": "practicing",
                     *       "section_id": "0192f2a0-0000-7000-8000-000000000010"
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptSummary"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getAttemptDetail: {
        parameters: {
            query: {
                /** @description The learner the attempt must belong to. */
                user_id: string;
                /** @description The grade to read; the newest when absent. */
                grade_version?: number;
            };
            header?: never;
            path: {
                /** @description The attempt; one that is not the user's answers 404. */
                attempt_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The graded questions of the attempt. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "attempt_id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *       "user_id": "0192f9a0-0000-7000-8000-0000000000aa",
                     *       "skill": "listening",
                     *       "mode": "exam",
                     *       "state": "graded",
                     *       "section_id": "0192f2a0-0000-7000-8000-000000000010",
                     *       "test_id": "0192f2a0-0000-7000-8000-000000000011",
                     *       "version_id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "grade_version": 1,
                     *       "graded_at": "2026-12-15T09:30:00Z",
                     *       "flags": [
                     *         "INTERRUPTED"
                     *       ],
                     *       "questions": [
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e12",
                     *           "number": 12,
                     *           "part": 2,
                     *           "type": "note_completion",
                     *           "correct": false,
                     *           "given": "libary",
                     *           "accepted": [
                     *             "library"
                     *           ],
                     *           "evidence": {
                     *             "text": "The City Library is open to everyone.",
                     *             "start_ms": 184200,
                     *             "end_ms": 188900
                     *           }
                     *         },
                     *         {
                     *           "question_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d1e13",
                     *           "number": 13,
                     *           "part": 2,
                     *           "type": "multiple_choice_many",
                     *           "correct": true,
                     *           "given": [
                     *             "north"
                     *           ],
                     *           "accepted": [
                     *             "north"
                     *           ],
                     *           "group": {
                     *             "id": "0192f2a0-0000-7000-8000-000000000001",
                     *             "questions": [
                     *               13,
                     *               14
                     *             ],
                     *             "order": "any"
                     *           }
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["AttemptDetail"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The attempt has no grade, or not that `grade_version` (code NOT_GRADED). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getActiveExam: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The learner. */
                user_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The open exam, or the empty answer. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ActiveExam"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listHistory: {
        parameters: {
            query?: {
                /** @description Only this skill. */
                skill?: "listening" | "reading" | "writing" | "speaking";
                /** @description Only this mode. */
                mode?: components["schemas"]["AttemptMode"];
                /** @description Only attempts submitted at or after this instant. */
                from?: string;
                /** @description Only attempts submitted before this instant; must be after `from`. */
                to?: string;
                /** @description Only attempts of these tests. Repeat the parameter for several. */
                test_id?: string[];
                /** @description Page size. */
                limit?: number;
                /** @description The `next_cursor` of the previous page. */
                cursor?: string;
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
                     *       "items": [
                     *         {
                     *           "attempt_id": "0192f9a0-7c3e-7b52-9a10-3d5e8f1a2b01",
                     *           "skill": "listening",
                     *           "mode": "exam",
                     *           "state": "graded",
                     *           "test_id": "0192f2a0-0000-7000-8000-000000000011",
                     *           "section_id": "0192f2a0-0000-7000-8000-000000000010",
                     *           "version_id": "0192f2a0-0000-7000-8000-000000000001",
                     *           "submitted_at": "2026-12-24T08:30:00Z",
                     *           "raw": 31,
                     *           "max": 40,
                     *           "band": 7,
                     *           "flags": [],
                     *           "source_kind": "user_upload"
                     *         }
                     *       ],
                     *       "next_cursor": null
                     *     }
                     */
                    "application/json": components["schemas"]["HistoryPage"];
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
    listPracticeAudit: {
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
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
}
