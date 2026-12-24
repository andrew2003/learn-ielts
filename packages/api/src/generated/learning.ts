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
         * @description F10-R01, F03-R04. A learner who has not placed or skipped is at level 1 with reason DEFAULT_LEVEL. Level 1 to 4 is the `level` of the AI lessons. `open_part` starts at 1 and rises with the results of the guided listening sessions.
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
    "/api/v1/dictionary/lookup": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Look a word up.
         * @description F07-R02, F02-R08. Also suggests spellings, and English words for a Vietnamese query. No match answers 200 with empty `entries`. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        get: operations["lookupWord"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * List the learner's cards, newest first.
         * @description F07-R01, F07-R14. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        get: operations["listCards"];
        put?: never;
        /**
         * Make a card.
         * @description F07-R01. One card per meaning: when the card of that meaning exists, the context is added to it and the answer is 200. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        post: operations["createCard"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards/{card_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get one card.
         * @description F07-R01, F07-R06. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getCard"];
        put?: never;
        post?: never;
        /**
         * Delete a card (it can be restored).
         * @description F13-R01. A card changed after `revision` is not deleted. A record that is not the caller's answers 404, never 403.
         */
        delete: operations["deleteCard"];
        options?: never;
        head?: never;
        /**
         * Edit fields of a card.
         * @description F07-R07, F13-R01. Each edit carries the revision of its field: a stale one is listed in `conflicts` and the others are applied. The learner's edit is never overwritten by original or AI data. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        patch: operations["updateCard"];
        trace?: never;
    };
    "/api/v1/cards/{card_id}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Bring a deleted card back.
         * @description F13-R01. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        post: operations["restoreCard"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards/{card_id}/contexts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Save a sentence on a card.
         * @description F07-R15. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        post: operations["addCardContext"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards/{card_id}/state": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Set the state of a card or its `use` memory.
         * @description F07-R03, F07-R12. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        post: operations["setCardState"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards/{card_id}/verify-cambridge": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Mark a card as checked against Cambridge.
         * @description F07-R02. The learner checks on the Cambridge site; nothing is read from it. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        post: operations["verifyCardWithCambridge"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards/{card_id}/autofill": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ask AI to fill the empty fields.
         * @description F07-R01, F07-R07. Fields the learner wrote are not touched. Read the card to see the result. A record that is not the caller's answers 404, never 403.
         */
        post: operations["autofillCard"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards/{card_id}/clips": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get real audio pieces that say the word.
         * @description F07-R05, F07-R15, F02-R18. Sections under an open exam are left out. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getCardClips"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards/imports": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Preview a list of words before saving it.
         * @description F07-R01. Nothing becomes a card until the preview is committed. A list has at most 1000 rows.
         */
        post: operations["previewCardImport"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cards/imports/{import_id}/commit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Save a previewed list.
         * @description F07-R01. A record that is not the caller's answers 404, never 403.
         */
        post: operations["commitCardImport"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/reviews/queue": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get today's reviews.
         * @description F07-R03, F07-R09, F07-R10. With `games` absent or false, `game` is always `flashcard`. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        get: operations["getReviewQueue"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/sync/reviews": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Send a batch of reviews, also ones made offline.
         * @description F07-R03, F07-R10, F07-R19, F13-R01. Reviews are only added, never changed; an undo adds a row. The schedule is recomputed from the log in `reviewed_at` order. A repeated `op_id` goes to `duplicates`. A review may name the id a device gave to a card that `pushSyncChanges` merged: it counts for the card in `merged_into`, and `states` names that card. A card made offline is sent first: a review of a card the server does not have yet is UNKNOWN_CARD. Rejected codes: FUTURE_TIME, UNKNOWN_CARD, UNKNOWN_OP. Never locked by an exam: offline reviews are not lost and only dates come back.
         */
        post: operations["syncReviews"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/decks": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * List the system decks and the learner's own.
         * @description F07-R01, F07-R14.
         */
        get: operations["listDecks"];
        put?: never;
        /**
         * Make a deck.
         * @description F07-R14.
         */
        post: operations["createDeck"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/decks/{deck_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get a deck and its words.
         * @description F07-R01. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getDeck"];
        put?: never;
        post?: never;
        /**
         * Delete a deck of the learner.
         * @description F07-R14. A record that is not the caller's answers 404, never 403.
         */
        delete: operations["deleteDeck"];
        options?: never;
        head?: never;
        /**
         * Change a deck of the learner.
         * @description F07-R14. A record that is not the caller's answers 404, never 403.
         */
        patch: operations["updateDeck"];
        trace?: never;
    };
    "/api/v1/decks/{deck_id}/add": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Add words of a deck to the learner's cards.
         * @description F07-R01. A record that is not the caller's answers 404, never 403.
         */
        post: operations["addDeckCards"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/games/{kind}/rounds": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Get one round of a game.
         * @description F07-R04, F07-R10. The client rates the answer itself and sends it with `syncReviews`; a round does not change any schedule. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        post: operations["startGameRound"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/progress/vocab": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get vocabulary statistics.
         * @description F07-R13. Counts and rates only; no word meaning.
         */
        get: operations["getVocabProgress"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/collocations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * List the learner's collocations, newest first.
         * @description F07-R20, F07-R21. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        get: operations["listCollocations"];
        put?: never;
        /**
         * Add a collocation.
         * @description F07-R20, F07-R26. One card per phrase: when the phrase exists, the example is added to it and the answer is 200. An example without the phrase is 422 at `example`, code PHRASE_NOT_IN_SENTENCE. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        post: operations["createCollocation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/collocations/suggestions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Phrases suggested from the learner's lessons and errors.
         * @description F07-R17, F07-R22. Lessons the learner did recently are read in the background; `pending` says one is still being read. Only phrases also listed in DANTE are suggested, newest first, at most 30, and `attribution` credits it. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        get: operations["listCollocationSuggestions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/collocations/sessions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Start or resume today's collocation session.
         * @description F07-R23, F07-R25. An open session of the same study day with items left is returned again. With nothing to study `id` is null and `items` is empty. No two phrases of one session share a verb or a topic. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        post: operations["startCollocationSession"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/collocations/sessions/{session_id}/answers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Answer the current step of one phrase.
         * @description F07-R23, F07-R24. The whole phrase is asked, never one word of it. A repeated `op_id` answers the stored result. A step that is not the current one is 409 WRONG_STEP. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        post: operations["answerCollocationStep"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/collocations/{collocation_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Get one collocation.
         * @description F07-R20. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getCollocation"];
        put?: never;
        post?: never;
        /**
         * Delete a collocation (it can be restored).
         * @description F13-R01. A collocation changed after `revision` is not deleted. A record that is not the caller's answers 404, never 403.
         */
        delete: operations["deleteCollocation"];
        options?: never;
        head?: never;
        /**
         * Edit fields of a collocation.
         * @description F07-R20, F13-R01. Each edit carries the revision of its field: a stale one is listed in `conflicts` and the others are applied. The phrase and its pattern cannot be edited. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        patch: operations["updateCollocation"];
        trace?: never;
    };
    "/api/v1/collocations/{collocation_id}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Bring a deleted collocation back.
         * @description F13-R01. 422 DUPLICATE when another card has the phrase meanwhile. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        post: operations["restoreCollocation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/progress/collocations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Numbers about the learner's collocations.
         * @description F07-R29.
         */
        get: operations["getCollocationProgress"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/today": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * What to study in grammar today, with the reason for each item.
         * @description F08-R03. At most one new lesson, the reviews that are due and the errors made 3 times or more in 7 days. `resume` is the session left in the middle, if any.
         */
        get: operations["getGrammarToday"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/topics": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The topic map with the learner's mastery.
         * @description F08-R02, F08-R03. The whole map (about 60 topics), so there is no cursor. The order of `items` is the order chosen with `setGrammarOrder`. A topic without an approved lesson has `available: false`.
         */
        get: operations["listGrammarTopics"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/order": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Change the order of the topics.
         * @description F08-R02. `map` follows the levels, `errors_first` moves repeated errors to the front, `custom` uses `topic_codes`.
         */
        put: operations["setGrammarOrder"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/topics/{topic_code}/lesson": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The approved lesson of one topic.
         * @description F08-R01, F08-R02, F08-R06. A topic without an approved version answers 404. The exercises come with a session.
         */
        get: operations["getGrammarLesson"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/sessions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Start or resume a lesson or a review.
         * @description F08-R01. An open session of the same topic and mode is answered again with 200. A topic that is not available answers 404. Accepted answers are never part of the session before the learner answers. A game mode (`game_fix_error`, `game_reorder`) answers 404 with the code `NOT_ENOUGH_EXERCISES` when the topic has fewer than 4 active exercises of that kind.
         */
        post: operations["startGrammarSession"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/sessions/{session_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Read a grammar session.
         * @description F08-R01. Also used to wait for the AI feedback of an own sentence. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getGrammarSession"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Save the step of a session or finish it.
         * @description F08-R01. Leaving in the middle resumes at the saved step. On a game session (`game_fix_error`, `game_reorder`) a `step` is 422; only `finished` is accepted, and it returns the summary.
         */
        patch: operations["updateGrammarSession"];
        trace?: never;
    };
    "/api/v1/grammar/sessions/{session_id}/answers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Answer one exercise.
         * @description F08-R01, F08-R07, F08-R08. The server grades. An exercise with fixed answers is graded by rules (200). An own sentence is commented by AI later (202, `feedback.state: pending`); read the session until it is done. The same `op_id` again answers the stored answer. An exercise that is not part of the session is 422 with the field error NOT_IN_SESSION.
         */
        post: operations["answerGrammarExercise"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/answers/{answer_id}/dispute": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Disagree with the AI comment on an own sentence.
         * @description F08. The errors of a disputed answer are not counted. An answer without AI feedback is 409 NO_FEEDBACK.
         */
        post: operations["disputeGrammarFeedback"];
        /**
         * Take back the disagreement.
         * @description F08. The errors of the answer count again.
         */
        delete: operations["withdrawGrammarDispute"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/exercises/{exercise_id}/report": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Report a wrong exercise.
         * @description F08-R02. The exercise leaves the learner's statistics and goes to review.
         */
        post: operations["reportGrammarExercise"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/placement": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The grammar level check and its questions.
         * @description F08-R05. `level` is null until the check is done; a skipped check keeps level null.
         */
        get: operations["getGrammarPlacement"];
        put?: never;
        /**
         * Answer or skip the level check.
         * @description F08-R05. Send `skip: true` or the answers.
         */
        post: operations["placeGrammarLevel"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/grammar/search": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Look a topic up by keyword or error code.
         * @description F08-R02. Topics that are not ready are found too, with `available: false`.
         */
        get: operations["searchGrammar"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/daily-session": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Today's study session.
         * @description F10-R02, F10-R05. Built by rules for the learner's local day; every item has a reason code.
         */
        get: operations["getDailySession"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Remove, defer, replace, add or move items of today's session.
         * @description F10-R02. The ops are applied in order, all or none. `If-Match` is required (missing is 400); a session that changed since the ETag is 412. Every call that answers a `DailySession` gives its current `ETag`.
         */
        patch: operations["updateDailySession"];
        trace?: never;
    };
    "/api/v1/daily-session/items/{item_id}/progress": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Save that an item was started, paused or finished.
         * @description F10-R07. A paused item resumes at `position`. A record that is not the caller's answers 404, never 403.
         */
        post: operations["saveDailyItemProgress"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/daily-session/rebuild": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Propose today's session again.
         * @description F10-R02. `minutes` replaces the planned length for today only.
         */
        post: operations["rebuildDailySession"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/study-plan": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The study plan, chosen or suggested.
         * @description F10-R12. A plan saved with `saveStudyPlan` wins; else the minutes and days of the profile when the learner chose them (not listed in `defaults_used`); else a suggestion from the declared bands, with its reasons. The plan never promises a band.
         */
        get: operations["getStudyPlan"];
        /**
         * Save the learner's own study plan.
         * @description F10-R12. From now on this plan wins over the profile and the suggestion.
         */
        put: operations["saveStudyPlan"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/guided-sessions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Start or resume the 20-minute listening session.
         * @description F03-R01, F03-R23. An open session is answered again with 200. With no lesson that fits: 404 NO_CONTENT (being prepared). It shows word meanings, so while the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        post: operations["startGuidedSession"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/guided-sessions/{session_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Read a listening session.
         * @description F03-R01. While the learner has an exam open: 409 EXAM_IN_PROGRESS. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getGuidedSession"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Save the step and position of a listening session.
         * @description F03-R01, F03-R23. The clock is soft. The client starts the attempt in `practice` mode and reports `attempt_id`. `If-Match` is required (missing is 400); a stale one is 412. While the learner has an exam open: 409 EXAM_IN_PROGRESS.
         */
        patch: operations["updateGuidedSession"];
        trace?: never;
    };
    "/api/v1/progress/overview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Estimated bands, target, study minutes, calendar and the next thing to do.
         * @description F12-R01, F12-R03, F12-R06, F12-R07. A band is always an estimate.
         */
        get: operations["getProgressOverview"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/progress/skills/{skill}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Band over time, accuracy and speed of one skill.
         * @description F12-R01, F12-R04.
         */
        get: operations["getSkillProgress"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/progress/grammar": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Grammar mastery by level and topic.
         * @description F12-R05.
         */
        get: operations["getGrammarProgress"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/reports": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Weekly and monthly reports, newest first.
         * @description F12-R02.
         */
        get: operations["listReports"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/reports/{report_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * One report.
         * @description F12-R02, F12-R09. A report that is not the caller's answers 404.
         */
        get: operations["getReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/progress/export": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Download the progress as CSV or PDF.
         * @description F12-R02.
         */
        get: operations["exportProgress"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/errors/export": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Download the error log as CSV or PDF.
         * @description F09-R04.
         */
        get: operations["exportErrors"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/streak": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Study streak, streak protections and the make-up day.
         * @description F15-R01. The server counts the streak; days follow the learner's time zone.
         */
        get: operations["getStreak"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/rewards": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Points, badges and the weekly challenge.
         * @description F15-R02, F15-R07, F15-R08. When `enabled` is false the numbers are still returned and the client hides them.
         */
        get: operations["getRewards"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Turn points and badges on or off.
         * @description F15-R02.
         */
        patch: operations["updateRewards"];
        trace?: never;
    };
    "/api/v1/rewards/challenge": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Choose this week's challenge.
         * @description F15-R08. `code` is one of `challenge.options`.
         */
        put: operations["chooseWeeklyChallenge"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/learning/streak-compensation": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Give a day back to the streaks after a server failure.
         * @description F15-R01. Admin only. An absent `user_ids` means everyone.
         */
        post: operations["compensateStreak"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The inbox, newest first, with the unread count.
         * @description F15-R03, F15-R09. The server sends codes and params, never sentences.
         */
        get: operations["listNotifications"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications/read": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Mark notifications as read.
         * @description F15-R04. By id, or everything created up to `before`.
         */
        post: operations["markNotificationsRead"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications/{notification_id}/snooze": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Remind again later.
         * @description F15-R12. A notification that is not the caller's answers 404.
         */
        post: operations["snoozeNotification"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Groups, quiet hours and channels.
         * @description F15-R03, F15-R04, F15-R11. Server defaults: every group on every channel, quiet hours 22:00-07:00, `report_email` false. The reminder time is in the identity settings.
         */
        get: operations["getNotificationSettings"];
        /**
         * Change groups, quiet hours or the report email.
         * @description F15-R04, F15-R10. Only the sent fields change; a sent group replaces that group. Turning the `account` group off is 422.
         */
        put: operations["saveNotificationSettings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications/push-subscriptions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Register this browser for web push.
         * @description F15-R12.
         */
        post: operations["addPushSubscription"];
        /**
         * Stop web push for one endpoint.
         * @description F15-R04.
         */
        delete: operations["removePushSubscription"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications/channel-order": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Set which channel is tried first.
         * @description F15-R17. Each reminder goes to one channel; the next one is tried after 30 minutes without an opening.
         */
        put: operations["setChannelOrder"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications/test": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Send a test message on one channel.
         * @description F15-R11.
         */
        post: operations["testNotification"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications/telegram-link": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Make a one-time link that connects Telegram.
         * @description F15-R14.
         */
        post: operations["createTelegramLink"];
        /**
         * Disconnect Telegram.
         * @description F15-R14.
         */
        delete: operations["removeTelegramLink"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/notifications/calendar-feed": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Make the private calendar link.
         * @description F15-R15. The feed carries no study content.
         */
        post: operations["createCalendarFeed"];
        /**
         * Remove the calendar link.
         * @description F15-R15.
         */
        delete: operations["removeCalendarFeed"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/sync/changes": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * What changed since a cursor.
         * @description F13-R01.
         */
        get: operations["getSyncChanges"];
        put?: never;
        /**
         * Send the changes made offline.
         * @description F13-R01, F13-R03. The same `op_id` again counts as a duplicate. A delete against an edit keeps the edit and asks the learner. Word review events keep going to `/api/v1/sync/reviews`. Send the ops of one grammar topic in one call, so that a topic is reviewed with all the answers given for it. A call sent again with the same key and only another `sent_at` is the same call.
         */
        post: operations["pushSyncChanges"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/sync/pack": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Everything needed to study offline at level 1.
         * @description F13-R02, F13-R03, F13-R11. Holds the accepted answers of the learner's own grammar exercises, so they can be checked offline; the server grades again on sync. Refused while an exam is open.
         */
        get: operations["getSyncPack"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/audit/learning": {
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
        get: operations["listLearningAudit"];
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
            /** @description Absent means true: every keyword answered `known: false` becomes a word card, due today (F03-R18, F07-R01). */
            add_unknown_words?: boolean;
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
            /** @description The highest part offered in guided listening. It is 1, and raised to the next part (at most 4) when the learner gets about 70 % on a part. It never goes down and locks nothing in the library. */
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
        /** @enum {string} */
        MemoryKind: "read" | "listen" | "use";
        /** @enum {string} */
        ReviewRating: "again" | "hard" | "good" | "easy";
        /** @enum {string} */
        CardState: "active" | "known" | "suspended";
        /** @enum {string} */
        CardStage: "new" | "learning" | "review";
        /** @enum {string} */
        GameKind: "catch_sound" | "type_by_ear" | "synonym_pairs" | "patch_sentence" | "collocation_match";
        /** @enum {string} */
        ReviewGame: "flashcard" | "catch_sound" | "type_by_ear" | "synonym_pairs" | "patch_sentence" | "collocation_match";
        /** @enum {string} */
        FieldSource: "user" | "original" | "ai";
        /** @enum {string} */
        ContextSourceKind: "manual" | "listening" | "reading" | "error" | "deck" | "import";
        /** @enum {string} */
        CefrLevel: "A1" | "A2" | "B1" | "B2" | "C1" | "C2";
        /** @enum {string} */
        AutofillState: "idle" | "pending" | "failed";
        /** @enum {string} */
        CardField: "pos" | "ipa_uk" | "ipa_us" | "meaning_vi" | "meaning_en" | "word_family" | "paraphrases" | "collocations" | "topic" | "cefr" | "note";
        /** @enum {string} */
        DeckVisibility: "private" | "contribute";
        LocalizedText: {
            vi: string | null;
            en: string | null;
        };
        DictionaryLookup: {
            query: string;
            entries: components["schemas"]["DictionaryEntry"][];
            /** @description Spelling suggestions, or English words for a Vietnamese query. */
            suggestions: string[];
            /** @description Credit for the open dictionaries, as their licences ask (F07-R17). */
            attribution: components["schemas"]["Attribution"][];
        };
        Attribution: {
            source: string;
            licence: string;
            /** Format: uri */
            url: string;
        };
        DictionaryEntry: {
            headword: string;
            /** @description Open string; the client shows `Other` for an unknown value. */
            pos: string;
            ipa_uk: string | null;
            ipa_us: string | null;
            senses: components["schemas"]["DictionarySense"][];
            word_family: string[];
            /** Format: uri */
            cambridge_url: string;
        };
        DictionarySense: {
            /** Format: uuid */
            sense_id: string;
            meaning: components["schemas"]["LocalizedText"];
            examples: string[];
            cefr: components["schemas"]["CefrLevel"] | null;
        };
        CardMemory: {
            memory: components["schemas"]["MemoryKind"];
            enabled: boolean;
            /** Format: date-time */
            due_at: string | null;
            reps: number;
            lapses: number;
        };
        CardSummary: {
            /** Format: uuid */
            id: string;
            headword: string;
            pos: string | null;
            meaning: components["schemas"]["LocalizedText"];
            state: components["schemas"]["CardState"];
            stage: components["schemas"]["CardStage"];
            /** @description The word was not found in the dictionary. */
            needs_check: boolean;
            memories: components["schemas"]["CardMemory"][];
        };
        CardFieldInfo: {
            field: components["schemas"]["CardField"];
            source: components["schemas"]["FieldSource"];
            /** @description Send it back as `base_revision` when editing this field. */
            revision: number;
            /** @description There is a previous version to restore. */
            can_restore: boolean;
        };
        /** @description `start_ms` and `end_ms` are absent when the sentence has no audio. */
        CardContext: {
            /** Format: uuid */
            id: string;
            sentence: string;
            source_kind: components["schemas"]["ContextSourceKind"];
            /** Format: uuid */
            section_id: string | null;
            /** Format: uuid */
            attempt_id: string | null;
            start_ms?: number;
            end_ms?: number;
            /** Format: date-time */
            created_at: string;
        };
        CardContextInput: {
            sentence: string;
            source_kind: components["schemas"]["ContextSourceKind"];
            /** Format: uuid */
            section_id?: string;
            /** Format: uuid */
            attempt_id?: string;
            start_ms?: number;
            end_ms?: number;
        };
        CardPage: {
            items: components["schemas"]["CardSummary"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        CreateCardRequest: {
            headword: string;
            /**
             * Format: uuid
             * @description A sense of `lookupWord`. Absent means the most common meaning.
             */
            sense_id?: string;
            pos?: string;
            meaning_vi?: string;
            meaning_en?: string;
            context?: components["schemas"]["CardContextInput"];
            /** Format: uuid */
            deck_id?: string;
            /** @description Also train the `use` memory. */
            use_memory?: boolean;
        };
        CardMerged: {
            card: components["schemas"]["Card"];
            /**
             * Format: uuid
             * @description The existing card that got the context.
             */
            merged_into: string;
        };
        /** @description Exactly one of `value` or `restore_previous`. */
        CardEditOp: {
            field: components["schemas"]["CardField"];
            /** @description The field revision the edit was made from. */
            base_revision: number;
            value?: string | string[] | null;
            restore_previous?: boolean;
        };
        UpdateCardRequest: {
            ops: components["schemas"]["CardEditOp"][];
        };
        CardConflict: {
            field: components["schemas"]["CardField"];
            current_revision: number;
        };
        CardUpdateResult: {
            card: components["schemas"]["Card"];
            conflicts: components["schemas"]["CardConflict"][];
        };
        SetCardStateRequest: {
            state?: components["schemas"]["CardState"];
            use_memory?: boolean;
        };
        VerifyCardRequest: {
            verified: boolean;
        };
        AutofillAccepted: {
            /** @enum {string} */
            state: "pending";
        };
        /** @description `start_ms` and `end_ms` are positions inside the audio file of `audio_url`. */
        WordClip: {
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            version_id: string;
            /** Format: uuid */
            sentence_id: string;
            test_title: string;
            text: string;
            accent: string | null;
            /** Format: uri */
            audio_url: string;
            /** Format: date-time */
            expires_at: string;
            start_ms: number;
            end_ms: number;
        };
        CardClips: {
            items: components["schemas"]["WordClip"][];
            youglish_allowed: boolean;
        };
        CardImportRequest: {
            /** @enum {string} */
            kind: "paste" | "csv";
            text: string;
        } | {
            /** @enum {string} */
            kind: "xlsx";
            data_base64: string;
        };
        CardImportRow: {
            n: number;
            headword: string | null;
            /** @description Only the text the learner put in the list, never looked up or generated; null when the line has none. */
            meaning_vi: string | null;
            /** @enum {string} */
            status: "new" | "dup" | "error";
            code: string | null;
        };
        CardImportPreview: {
            /** Format: uuid */
            import_id: string;
            /** Format: date-time */
            expires_at: string;
            new_count: number;
            dup_count: number;
            error_count: number;
            rows: components["schemas"]["CardImportRow"][];
        };
        CommitCardImportRequest: {
            /** Format: uuid */
            deck_id?: string;
            skip_rows?: number[];
        };
        CardImportResult: {
            created: number;
            merged: number;
            skipped: number;
        };
        CardFace: {
            headword: string;
            pos: string | null;
            ipa_uk: string | null;
            ipa_us: string | null;
            meaning: components["schemas"]["LocalizedText"];
            sentence: string | null;
            /** Format: uri */
            audio_uk_url: string | null;
            /** Format: uri */
            audio_us_url: string | null;
            /** Format: uri */
            image_url: string | null;
            /** @description Fields the web labels `AI` (F07-R07). */
            ai_fields: components["schemas"]["CardField"][];
        };
        NextDue: {
            /** Format: date-time */
            again: string;
            /** Format: date-time */
            hard: string;
            /** Format: date-time */
            good: string;
            /** Format: date-time */
            easy: string;
        };
        ReviewItem: {
            /** @description Absent means `word`. */
            kind?: components["schemas"]["CardKind"];
            /** Format: uuid */
            card_id: string;
            memory: components["schemas"]["MemoryKind"];
            is_new: boolean;
            game: components["schemas"]["ReviewGame"];
            face: components["schemas"]["CardFace"];
            next_due: components["schemas"]["NextDue"];
            /** @description Options of the game named in `game`; empty for `flashcard` and for games without choices. */
            choices: components["schemas"]["GameChoice"][];
            /** @description Synonyms used by the game named in `game`; empty for `flashcard` and for games without synonyms. */
            synonyms: string[];
        };
        ReviewQueue: {
            items: components["schemas"]["ReviewItem"][];
            new_count: number;
            due_count: number;
            spread_days: number;
            estimated_minutes: number;
        };
        ReviewInput: {
            /** Format: uuid */
            op_id: string;
            /** Format: uuid */
            card_id: string;
            memory: components["schemas"]["MemoryKind"];
            game: components["schemas"]["ReviewGame"];
            rating: components["schemas"]["ReviewRating"];
            elapsed_ms: number;
            /** Format: date-time */
            reviewed_at: string;
        };
        ReviewUndoInput: {
            /** Format: uuid */
            op_id: string;
            /** Format: uuid */
            undo_op_id: string;
            /** Format: date-time */
            reviewed_at: string;
        };
        /**
         * Format: date-time
         * @description The clock of the device at the moment of this send, set again for every attempt. When it differs from the clock of the server by more than two minutes, every `reviewed_at` or `at` of the call is moved by that difference before anything else is checked. Absent means the times are used as sent.
         */
        SentAt: string;
        SyncReviewsRequest: {
            sent_at?: components["schemas"]["SentAt"];
            items: (components["schemas"]["ReviewInput"] | components["schemas"]["ReviewUndoInput"])[];
        };
        /** @description One answer per item: a wrong item never makes the others fail. */
        SyncReviewsResult: {
            applied: string[];
            duplicates: string[];
            rejected: {
                /** Format: uuid */
                op_id: string;
                /** @description `FUTURE_TIME`, `UNKNOWN_CARD` or `UNKNOWN_OP`. */
                code: string;
            }[];
            states: {
                /** Format: uuid */
                card_id: string;
                memory: components["schemas"]["MemoryKind"];
                /** Format: date-time */
                due_at: string;
            }[];
        };
        DeckSummary: {
            /** Format: uuid */
            id: string;
            title: string;
            /** @enum {string} */
            kind: "system" | "user";
            visibility: components["schemas"]["DeckVisibility"];
            word_count: number;
            in_my_cards_count: number;
        };
        DeckPage: {
            items: components["schemas"]["DeckSummary"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        DeckItem: {
            /** Format: uuid */
            item_id: string;
            headword: string;
            pos: string | null;
            meaning: components["schemas"]["LocalizedText"];
            /**
             * Format: uuid
             * @description The caller's card for this word, if there is one.
             */
            card_id: string | null;
        };
        DeckDetail: {
            deck: components["schemas"]["DeckSummary"];
            items: components["schemas"]["DeckItem"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        /** @description A deck without `visibility` is private. */
        CreateDeckRequest: {
            title: string;
            visibility?: components["schemas"]["DeckVisibility"];
        };
        UpdateDeckRequest: {
            title?: string;
            visibility?: components["schemas"]["DeckVisibility"];
            add_card_ids?: string[];
            remove_item_ids?: string[];
        };
        /** @description Without `item_ids` the whole deck is added. */
        AddDeckCardsRequest: {
            item_ids?: string[];
        };
        AddDeckCardsResult: {
            added: number;
            already_had: number;
        };
        StartGameRoundRequest: {
            size?: number;
        };
        GameChoice: {
            text: string;
            correct: boolean;
        };
        GameItem: {
            /** Format: uuid */
            card_id: string;
            memory: components["schemas"]["MemoryKind"];
            headword: string;
            pos: string | null;
            meaning: components["schemas"]["LocalizedText"];
            ipa_uk: string | null;
            ipa_us: string | null;
            sentence: string | null;
            /** Format: uri */
            audio_uk_url: string | null;
            /** Format: uri */
            audio_us_url: string | null;
            /** @description Empty for games without choices. */
            choices: components["schemas"]["GameChoice"][];
            synonyms: string[];
        };
        GameRound: {
            items: components["schemas"]["GameItem"][];
        };
        /** @description A `rate` is from 0 to 1 and null under 30 reviews. */
        VocabProgress: {
            states: {
                new: number;
                learning: number;
                review: number;
                known: number;
                suspended: number;
            };
            retention_30d: {
                reviews: number;
                rate: number | null;
            };
            by_memory: {
                memory: components["schemas"]["MemoryKind"];
                due_count: number;
                reviews_30d: number;
                rate: number | null;
            }[];
            read_not_heard_count: number;
            weak_topics: {
                topic: string;
                reviews: number;
                rate: number | null;
            }[];
            forecast: {
                /** Format: date */
                date: string;
                due_count: number;
            }[];
        };
        Card: {
            /** Format: uuid */
            id: string;
            headword: string;
            pos: string | null;
            meaning: components["schemas"]["LocalizedText"];
            state: components["schemas"]["CardState"];
            stage: components["schemas"]["CardStage"];
            /** @description The word was not found in the dictionary. */
            needs_check: boolean;
            memories: components["schemas"]["CardMemory"][];
            ipa_uk: string | null;
            ipa_us: string | null;
            word_family: string[];
            paraphrases: string[];
            collocations: string[];
            topic: string | null;
            cefr: components["schemas"]["CefrLevel"] | null;
            note: string | null;
            /** Format: uri */
            image_url: string | null;
            /** Format: uri */
            audio_uk_url: string | null;
            /** Format: uri */
            audio_us_url: string | null;
            contexts: components["schemas"]["CardContext"][];
            fields: components["schemas"]["CardFieldInfo"][];
            /** Format: date-time */
            cambridge_checked_at: string | null;
            autofill: components["schemas"]["AutofillState"];
            /** @description Revision of the whole card; `deleteCard` takes it. */
            revision: number;
            /** Format: date-time */
            created_at: string;
            /** Format: date-time */
            updated_at: string;
        };
        /** @enum {string} */
        CardKind: "word" | "collocation";
        /** @enum {string} */
        CollocationPattern: "verb_noun" | "adj_noun" | "noun_noun" | "adv_adj" | "verb_prep" | "adj_or_noun_prep";
        /** @enum {string} */
        L1Match: "same" | "different" | "unknown";
        /** @enum {string} */
        CollocationRegister: "formal" | "neutral" | "informal";
        /** @enum {string} */
        CollocationStep: "notice" | "contrast" | "recall" | "produce" | "done";
        /** @enum {string} */
        SessionStep: "notice" | "contrast" | "recall" | "produce" | "revisit";
        /** @enum {string} */
        CollocationSource: "manual" | "lesson" | "error" | "system";
        /** @enum {string} */
        CollocationField: "meaning_vi" | "meaning_en" | "topic" | "register" | "l1_match" | "wrong_pairing" | "variants" | "note" | "state" | "listen";
        CollocationSummary: {
            /** Format: uuid */
            id: string;
            phrase: string;
            pattern: components["schemas"]["CollocationPattern"];
            meaning: components["schemas"]["LocalizedText"];
            topic: string | null;
            register: components["schemas"]["CollocationRegister"] | null;
            l1_match: components["schemas"]["L1Match"];
            state: components["schemas"]["CardState"];
            stage: components["schemas"]["CardStage"];
            step: components["schemas"]["CollocationStep"];
            source: components["schemas"]["CollocationSource"];
            memories: components["schemas"]["CardMemory"][];
        };
        Collocation: {
            /** Format: uuid */
            id: string;
            phrase: string;
            pattern: components["schemas"]["CollocationPattern"];
            meaning: components["schemas"]["LocalizedText"];
            topic: string | null;
            register: components["schemas"]["CollocationRegister"] | null;
            l1_match: components["schemas"]["L1Match"];
            state: components["schemas"]["CardState"];
            stage: components["schemas"]["CardStage"];
            step: components["schemas"]["CollocationStep"];
            source: components["schemas"]["CollocationSource"];
            memories: components["schemas"]["CardMemory"][];
            wrong_pairing: string | null;
            variants: string[];
            note: string | null;
            contexts: components["schemas"]["CardContext"][];
            fields: {
                field: components["schemas"]["CollocationField"];
                revision: number;
            }[];
            revision: number;
            /** Format: date-time */
            created_at: string;
            /** Format: date-time */
            updated_at: string;
            sentence_check?: components["schemas"]["CollocationSentenceCheck"];
        };
        /** @description F07-R23. The check of the last sentence the learner wrote with this phrase. It is made in the background and never changes a schedule or a step: read the collocation again while `state` is `pending`. `verdict`, `comment` and `suggestion` are there only when `state` is `ready`. At most 20 sentences are checked per study day. */
        CollocationSentenceCheck: {
            sentence: string;
            /** @enum {string} */
            state: "pending" | "ready" | "failed";
            /** @enum {string} */
            verdict?: "correct" | "needs_work" | "unsure";
            comment?: components["schemas"]["LocalizedText"];
            suggestion?: string;
            /**
             * @description A code the app turns into its own text. The answer comes from a model.
             * @enum {string}
             */
            label: "AI";
        };
        CollocationPage: {
            items: components["schemas"]["CollocationSummary"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        CreateCollocationRequest: {
            /** @description Two to six words. */
            phrase: string;
            pattern: components["schemas"]["CollocationPattern"];
            meaning_vi: string;
            meaning_en?: string;
            example?: string;
            /**
             * @description Absent means `manual`.
             * @enum {string}
             */
            source_kind?: "manual" | "listening" | "reading" | "error";
            /** Format: uuid */
            section_id?: string;
            /** @description A topic code of the taxonomy. */
            topic?: string;
            register?: components["schemas"]["CollocationRegister"];
            /** @description Absent means `unknown`. */
            l1_match?: components["schemas"]["L1Match"];
            wrong_pairing?: string;
            variants?: string[];
        };
        CollocationMerged: {
            collocation: components["schemas"]["Collocation"];
            /** Format: uuid */
            merged_into: string;
        };
        CollocationEditOp: {
            field: components["schemas"]["CollocationField"];
            base_revision: number;
            /** @description `variants` takes a list, `listen` a boolean, the others text; null empties an optional field. */
            value: string | string[] | boolean | null;
        };
        UpdateCollocationRequest: {
            ops: components["schemas"]["CollocationEditOp"][];
        };
        CollocationUpdateResult: {
            collocation: components["schemas"]["Collocation"];
            conflicts: {
                field: components["schemas"]["CollocationField"];
                current_revision: number;
            }[];
        };
        CollocationSuggestion: {
            phrase: string;
            pattern: components["schemas"]["CollocationPattern"];
            meaning_vi: string;
            l1_match: components["schemas"]["L1Match"];
            evidence: string;
            source_ref: {
                /** Format: uuid */
                section_id: string;
                /** Format: uuid */
                sentence_id: string;
            };
            flags: string[];
        };
        CollocationSuggestions: {
            items: components["schemas"]["CollocationSuggestion"][];
            /** @description A lesson is still being read. Call again later for more. */
            pending: boolean;
            /** @description The credit of the list the phrases were checked against. When it is not null the screen shows it under the suggestions. */
            attribution: string | null;
        };
        StartCollocationSessionRequest: {
            /** @description Absent means 10. */
            limit?: number;
        };
        CollocationSessionItem: {
            /** Format: uuid */
            collocation_id: string;
            step: components["schemas"]["SessionStep"];
            is_new: boolean;
            pattern: components["schemas"]["CollocationPattern"];
            l1_match: components["schemas"]["L1Match"];
            meaning: components["schemas"]["LocalizedText"];
            /** @description Given only at `notice` and `produce`. */
            phrase: string | null;
            /** @description At `recall` and `revisit` the phrase is blanked as `____`. */
            sentence: string | null;
            /** @description Only at `contrast`, and only when a wrong pairing is known. */
            choices: components["schemas"]["GameChoice"][];
        };
        CollocationSession: {
            /** Format: uuid */
            id: string | null;
            items: components["schemas"]["CollocationSessionItem"][];
            new_count: number;
            revisit_count: number;
        };
        CollocationAnswerRequest: {
            /** Format: uuid */
            op_id: string;
            /** Format: uuid */
            collocation_id: string;
            step: components["schemas"]["SessionStep"];
            /** @description Empty for a step with nothing to type. */
            value: string;
            elapsed_ms?: number;
        };
        CollocationAnswerResult: {
            correct: boolean;
            accepted: string[];
            feedback: ("CLOSE_SPELLING" | "PHRASE_MISSING") | null;
            next: components["schemas"]["CollocationSessionItem"] | null;
            session_done: boolean;
        };
        CollocationProgress: {
            learning: number;
            remembered: number;
            used_in_writing: number;
            wrong_pairs: {
                /** Format: uuid */
                collocation_id: string;
                phrase: string;
                typed: string;
                count: number;
            }[];
        };
        /** @description A grammar topic such as `GR-2-04` (level and number). */
        TopicCode: string;
        /** @enum {string} */
        ExerciseKind: "choose_answer" | "fill_blank" | "verb_form" | "fix_error" | "reorder" | "combine" | "rewrite" | "own_sentence";
        /** @enum {string} */
        LessonStep: "examples" | "rule" | "practice" | "use" | "wrap_up";
        /**
         * @description `game_fix_error` and `game_reorder` are rounds of a grammar game (F08-R09). A game session always has `step` `practice` and holds up to 8 active exercises of one kind (`fix_error` or `reorder`) of the topic. Answers are graded and explained like in any session. A game session never changes mastery, the review schedule or error counts.
         * @enum {string}
         */
        GrammarSessionMode: "lesson" | "review" | "game_fix_error" | "game_reorder";
        /**
         * @description `usable` cannot be reached before Writing and Speaking exist; the screen says so.
         * @enum {string}
         */
        MasteryLevel: "not_started" | "learning" | "good_at_exercises" | "usable";
        /** @enum {string} */
        TopicOrderMode: "map" | "errors_first" | "custom";
        /**
         * @description `ai_checked` is written by AI and checked automatically. The screen shows the label.
         * @enum {string}
         */
        ContentOrigin: "ai_checked" | "ai_generated" | "teacher_reviewed";
        /** @description Why something is proposed. The client writes the text; the server sends no sentences. */
        PlanReason: {
            /** @description Open string. Known: REVIEW_DUE, REPEATED_ERROR, NEXT_TOPIC, WEAK_SKILL, SKILL_NOT_SEEN, LIGHT_AFTER_BREAK, EXAM_SOON, ADDED_BY_YOU, GAP_TO_TARGET, BELOW_BAND_4, TARGET_FAR, NEXT_PART, NO_BANDS. */
            code: string;
            params: {
                count?: number;
                days?: number;
                error_code?: components["schemas"]["ErrorCode"];
                skill?: components["schemas"]["Skill"];
                topic_code?: components["schemas"]["TopicCode"];
            };
        };
        GrammarTodayItem: {
            /** @enum {string} */
            kind: "new_lesson" | "review" | "repeated_error";
            topic_code: components["schemas"]["TopicCode"];
            title: components["schemas"]["LocalizedText"];
            mastery: components["schemas"]["MasteryLevel"];
            minutes: number;
            reason: components["schemas"]["PlanReason"];
        };
        GrammarToday: {
            items: components["schemas"]["GrammarTodayItem"][];
            resume: {
                /** Format: uuid */
                session_id: string;
                topic_code: components["schemas"]["TopicCode"];
                step: components["schemas"]["LessonStep"];
            } | null;
        };
        GrammarTopicSummary: {
            code: components["schemas"]["TopicCode"];
            level: number;
            title: components["schemas"]["LocalizedText"];
            error_codes: components["schemas"]["ErrorCode"][];
            prerequisites: components["schemas"]["TopicCode"][];
            /** @description False means "in preparation". */
            available: boolean;
            mastery: components["schemas"]["MasteryLevel"];
            /** Format: date-time */
            next_review_at: string | null;
        };
        SetGrammarOrderRequest: {
            mode: components["schemas"]["TopicOrderMode"];
            topic_codes?: components["schemas"]["TopicCode"][];
        };
        GrammarLesson: {
            topic_code: components["schemas"]["TopicCode"];
            version: number;
            level: number;
            title: components["schemas"]["LocalizedText"];
            origin: components["schemas"]["ContentOrigin"];
            examples: {
                sentence: string;
                translation_vi: string | null;
                from_your_work: boolean;
            }[];
            rule: components["schemas"]["LocalizedText"];
            common_mistakes: {
                wrong: string;
                right: string;
                note: components["schemas"]["LocalizedText"];
            }[];
            use_task: components["schemas"]["LocalizedText"];
            sources: {
                title: string;
                /** Format: uri */
                url: string;
            }[];
        };
        /** @description One exercise as the learner sees it before answering. */
        GrammarExercise: {
            /** Format: uuid */
            exercise_id: string;
            kind: components["schemas"]["ExerciseKind"];
            instruction: components["schemas"]["LocalizedText"];
            text: string | null;
            /** @description Only for `choose_answer`, else empty. */
            options: string[];
            /** @description Only for `reorder`, else empty. */
            pieces: string[];
            origin: components["schemas"]["ContentOrigin"];
        };
        /** @description Feedback only: no score, and no change of mastery for now. */
        SentenceFeedback: {
            /** @enum {string} */
            state: "pending" | "done" | "failed";
            /** @description The AI is not sure; the screen says to check. */
            needs_check: boolean;
            issues: {
                /** @description Copied from the learner's sentence. */
                quote: string;
                error_code: components["schemas"]["ErrorCode"];
                correction: string;
                explanation: components["schemas"]["LocalizedText"];
            }[];
            /** @constant */
            ai: true;
        };
        /** @description A text, or the pieces in order. */
        GrammarAnswerValue: string | string[];
        GrammarAnswer: {
            /** Format: uuid */
            answer_id: string;
            /** Format: uuid */
            exercise_id: string;
            value: components["schemas"]["GrammarAnswerValue"];
            correct: boolean | null;
            accepted: string[];
            explanation: components["schemas"]["LocalizedText"] | null;
            error_code: components["schemas"]["ErrorCode"] | null;
            feedback: components["schemas"]["SentenceFeedback"] | null;
            disputed: boolean;
        };
        StartGrammarSessionRequest: {
            topic_code: components["schemas"]["TopicCode"];
            mode: components["schemas"]["GrammarSessionMode"];
        };
        UpdateGrammarSessionRequest: {
            step?: components["schemas"]["LessonStep"];
            finished?: boolean;
        };
        AnswerGrammarExerciseRequest: {
            /** Format: uuid */
            op_id: string;
            /** Format: uuid */
            exercise_id: string;
            value: components["schemas"]["GrammarAnswerValue"];
        };
        GrammarSession: {
            /** Format: uuid */
            session_id: string;
            topic_code: components["schemas"]["TopicCode"];
            mode: components["schemas"]["GrammarSessionMode"];
            lesson_version: number;
            step: components["schemas"]["LessonStep"];
            /** @enum {string} */
            state: "open" | "finished";
            exercises: components["schemas"]["GrammarExercise"][];
            answers: components["schemas"]["GrammarAnswer"][];
            summary: {
                answered: number;
                correct: number;
                mastery_before: components["schemas"]["MasteryLevel"];
                mastery_after: components["schemas"]["MasteryLevel"];
                /** Format: date-time */
                next_review_at: string | null;
            } | null;
        };
        ReportGrammarExerciseRequest: {
            /** @enum {string} */
            reason: "two_correct_answers" | "wrong_answer" | "typo" | "unclear" | "other";
            note?: string;
        };
        GrammarPlacement: {
            /** @enum {string} */
            state: "not_done" | "done" | "skipped";
            level: number | null;
            questions: components["schemas"]["GrammarExercise"][];
        };
        PlaceGrammarLevelRequest: {
            /** @constant */
            skip: true;
        } | {
            answers: {
                /** Format: uuid */
                exercise_id: string;
                value: components["schemas"]["GrammarAnswerValue"];
            }[];
        };
        GrammarPlacementResult: {
            /** @enum {string} */
            state: "not_done" | "done" | "skipped";
            level: number | null;
        };
        GrammarSearchResult: {
            items: {
                topic_code: components["schemas"]["TopicCode"];
                title: components["schemas"]["LocalizedText"];
                level: number;
                available: boolean;
                /** @enum {string} */
                matched: "error_code" | "keyword";
            }[];
        };
        /** @enum {string} */
        DailyItemKind: "vocab_review" | "grammar_lesson" | "grammar_review" | "error_fix" | "listening_guided" | "listening_exercise";
        /** @description Where a paused item continues. */
        ResumePosition: {
            step: string | null;
            index: number | null;
            /** Format: uuid */
            ref_id: string | null;
        };
        ResumePositionInput: {
            step?: string | null;
            index?: number | null;
            /** Format: uuid */
            ref_id?: string | null;
        };
        DailyItem: {
            /** Format: uuid */
            item_id: string;
            kind: components["schemas"]["DailyItemKind"];
            title: components["schemas"]["LocalizedText"] | null;
            minutes: number;
            reason: components["schemas"]["PlanReason"];
            /** @enum {string} */
            state: "pending" | "in_progress" | "paused" | "done";
            position: components["schemas"]["ResumePosition"] | null;
            target: {
                topic_code: components["schemas"]["TopicCode"] | null;
                /** Format: uuid */
                section_id: string | null;
                /** Format: uuid */
                pattern_id: string | null;
            };
        };
        DailySession: {
            /**
             * Format: date
             * @description The learner's local day.
             */
            date: string;
            /** @enum {string} */
            state: "planned" | "in_progress" | "done";
            minutes_planned: number;
            /** @description A light session after a break. */
            light: boolean;
            items: components["schemas"]["DailyItem"][];
            minutes_this_week: number;
            due_words: number;
            exam_in_days: number | null;
        };
        DailyOp: {
            /** @constant */
            op: "remove";
            /** Format: uuid */
            item_id: string;
        } | {
            /** @constant */
            op: "defer";
            /** Format: uuid */
            item_id: string;
        } | {
            /** @constant */
            op: "replace";
            /** Format: uuid */
            item_id: string;
            kind: components["schemas"]["DailyItemKind"];
        } | {
            /** @constant */
            op: "add";
            kind: components["schemas"]["DailyItemKind"];
            minutes?: number;
        } | {
            /** @constant */
            op: "move";
            /** Format: uuid */
            item_id: string;
            to_index: number;
        };
        UpdateDailySessionRequest: {
            ops: components["schemas"]["DailyOp"][];
        };
        SaveDailyItemProgressRequest: {
            /** @enum {string} */
            state: "in_progress" | "paused" | "done";
            position?: components["schemas"]["ResumePositionInput"];
        };
        RebuildDailySessionRequest: {
            minutes?: number;
        };
        /** @description `user` is the plan saved by the learner, or their profile choice; `suggested` comes from the declared bands. It never promises a band. */
        StudyPlan: {
            sessions_per_week: number;
            minutes: number;
            /** Format: date */
            target_date: string | null;
            /** @enum {string} */
            source: "user" | "suggested";
            reasons: components["schemas"]["PlanReason"][];
            warnings: components["schemas"]["PlanReason"][];
        };
        SaveStudyPlanRequest: {
            sessions_per_week: number;
            minutes: number;
            /** Format: date */
            target_date?: string | null;
        };
        /**
         * @description Planned minutes 3, 4, 6, 5 and 2. The clock is soft.
         * @enum {string}
         */
        GuidedStep: "keywords" | "listen" | "diagnose" | "fix" | "wrap_up";
        /** @description The client starts the attempt in `practice` mode and reports `attempt_id`. */
        GuidedSession: {
            /** Format: uuid */
            session_id: string;
            /** @enum {string} */
            state: "open" | "finished";
            step: components["schemas"]["GuidedStep"];
            position_ms: number;
            steps: {
                step: components["schemas"]["GuidedStep"];
                minutes: number;
            }[];
            /** Format: uuid */
            test_id: string;
            /** Format: uuid */
            version_id: string;
            /** Format: uuid */
            section_id: string;
            part: number;
            /** Format: uuid */
            attempt_id: string | null;
            keywords: {
                headword: string;
                meaning: components["schemas"]["LocalizedText"];
                /** Format: uuid */
                card_id: string | null;
            }[];
            previous: {
                correct: number;
                total: number;
            } | null;
            result: {
                correct: number;
                total: number;
            } | null;
            reason: components["schemas"]["PlanReason"];
        };
        StartGuidedSessionRequest: {
            /** @enum {string} */
            skill: "listening";
        };
        UpdateGuidedSessionRequest: {
            step?: components["schemas"]["GuidedStep"];
            position_ms?: number;
            /** Format: uuid */
            attempt_id?: string;
            finished?: boolean;
        };
        /** @description F12-R01, F12-R06. A band is always an estimate and a range. There is no overall band before all four skills exist. */
        SkillBand: {
            skill: components["schemas"]["Skill"];
            available: boolean;
            band: {
                low: number;
                high: number;
            } | null;
            /** @enum {string} */
            basis: "none" | "provisional" | "estimate";
            valid_exams: number;
            need_more: number;
        };
        ProgressOverview: {
            bands: components["schemas"]["SkillBand"][];
            /** @description Not given before four skills (F12-R06). */
            overall: null;
            /** @description Open string. Known: NEEDS_FOUR_SKILLS. */
            overall_reason: string;
            target_band: number | null;
            exam_in_days: number | null;
            week: {
                minutes: number;
                goal_minutes: number;
                days: {
                    /** Format: date */
                    date: string;
                    minutes: number;
                }[];
            };
            month: {
                /** Format: date */
                date: string;
                minutes: number;
                goal_met: boolean;
            }[];
            next_action: {
                kind: components["schemas"]["DailyItemKind"];
                reason: components["schemas"]["PlanReason"];
            } | null;
        };
        BandPoint: {
            /** Format: date-time */
            at: string;
            /** Format: uuid */
            attempt_id: string;
            low: number | null;
            high: number | null;
            /** @description True only for the exams the estimate averages now (at most the 3 newest valid ones of the last 60 days). A valid exam that is not used has `counted: false` and `excluded: null`. */
            counted: boolean;
            /** @enum {string|null} */
            excluded: "interrupted" | "poor_audio" | "unverified" | "ai_answers_unchecked" | "retake" | "incomplete" | null;
        };
        AttemptScore: {
            /** Format: uuid */
            attempt_id: string;
            /** Format: date-time */
            at: string;
            correct: number;
            total: number;
        };
        SkillProgress: {
            skill: components["schemas"]["Skill"];
            available: boolean;
            points: components["schemas"]["BandPoint"][];
            /** @description Tests made by AI, drawn apart. */
            ai_points: components["schemas"]["BandPoint"][];
            markers: {
                /** Format: date-time */
                at: string;
                /** @enum {string} */
                kind: "model_changed" | "band_table_changed";
            }[];
            by_question_type: {
                question_type: components["schemas"]["QuestionTypeSlug"];
                answered: number;
                correct: number;
            }[];
            by_topic: {
                topic: string;
                answered: number;
                correct: number;
            }[];
            level: {
                current: number;
                missing: components["schemas"]["PlanReason"][];
            } | null;
            median_seconds_per_question: number | null;
            compare: {
                latest: components["schemas"]["AttemptScore"];
                previous: components["schemas"]["AttemptScore"];
            } | null;
        };
        GrammarProgress: {
            levels: {
                level: number;
                not_started: number;
                learning: number;
                good_at_exercises: number;
                usable: number;
            }[];
            topics: {
                topic_code: components["schemas"]["TopicCode"];
                title: components["schemas"]["LocalizedText"];
                mastery: components["schemas"]["MasteryLevel"];
                /** Format: date-time */
                next_review_at: string | null;
            }[];
        };
        ReportSummary: {
            /** Format: uuid */
            id: string;
            /** @enum {string} */
            kind: "weekly" | "monthly";
            /** Format: date */
            period_start: string;
            /** Format: date */
            period_end: string;
            /** Format: date-time */
            created_at: string;
        };
        Report: {
            /** Format: uuid */
            id: string;
            /** @enum {string} */
            kind: "weekly" | "monthly";
            /** Format: date */
            period_start: string;
            /** Format: date */
            period_end: string;
            /** Format: date-time */
            created_at: string;
            minutes: number;
            days_studied: number;
            band_changes: {
                skill: components["schemas"]["Skill"];
                from: {
                    low: number;
                    high: number;
                } | null;
                to: {
                    low: number;
                    high: number;
                } | null;
            }[];
            top_errors: {
                /** Format: uuid */
                pattern_id: string;
                code: components["schemas"]["PatternCode"];
                count: number;
            }[];
            improvement: components["schemas"]["PlanReason"] | null;
            next_action: components["schemas"]["PlanReason"] | null;
            /** @description Monthly reports only; empty for a weekly one. */
            weeks: {
                /** Format: date */
                week_start: string;
                minutes: number;
            }[];
            gap_to_target: number | null;
            comment: {
                text: string;
                /** @constant */
                ai: true;
            } | null;
        };
        Streak: {
            current: number;
            longest: number;
            today: {
                minutes: number;
                counted: boolean;
                goal_minutes: number;
                goal_met: boolean;
            };
            protects_left: number;
            makeup: {
                /** Format: date */
                date: string;
                minutes_required: number;
                minutes_done: number;
                /** Format: date */
                expires_on: string;
            } | null;
            days: {
                /** Format: date */
                date: string;
                /** @enum {string} */
                state: "studied" | "protected" | "made_up" | "missed" | "today";
            }[];
        };
        Rewards: {
            enabled: boolean;
            points_total: number;
            points_today: number;
            daily_cap: number;
            badges: {
                code: string;
                /** Format: date-time */
                earned_at: string | null;
            }[];
            challenge: {
                code: string;
                done: number;
                target: number;
                /** Format: date */
                week_start: string;
                options: string[];
            } | null;
        };
        /** @enum {string} */
        NotificationGroup: "study" | "result" | "content" | "account";
        /**
         * @description Email is not a study channel (F15-R11).
         * @enum {string}
         */
        Channel: "inbox" | "push" | "telegram" | "calendar";
        Notification: {
            /** Format: uuid */
            id: string;
            group: components["schemas"]["NotificationGroup"];
            /** @description Open string. Known: REVIEW_DUE, STREAK_AT_RISK, RESULT_READY, CONTENT_REVIEWED, NEW_CONTENT, REPORT_READY, ACCOUNT, AI_ACCOUNT_ALERT. */
            kind: string;
            params: {
                count?: number;
                minutes?: number;
                skill?: components["schemas"]["Skill"];
                decision?: string;
                /** @description `AI_ACCOUNT_ALERT` only. Open string. Known: warn70, warn90, exhausted, rejected, no_standby. */
                level?: string;
                /** @description `AI_ACCOUNT_ALERT` only: the AI provider of the account. */
                provider?: string;
                /** @description `AI_ACCOUNT_ALERT` only: whether the backup account is in use. */
                on_standby?: boolean;
            };
            target: {
                /** @enum {string} */
                screen: "vocab_review" | "grammar" | "daily_session" | "attempt_result" | "test" | "report" | "settings" | "admin_ai";
                /** Format: uuid */
                id: string | null;
            };
            /** Format: date-time */
            created_at: string;
            /** Format: date-time */
            read_at: string | null;
        };
        NotificationGroupSetting: {
            group: components["schemas"]["NotificationGroup"];
            channels: {
                inbox: boolean;
                push: boolean;
                telegram: boolean;
                calendar: boolean;
            };
        };
        NotificationSettings: {
            groups: components["schemas"]["NotificationGroupSetting"][];
            quiet_start: string;
            quiet_end: string;
            report_email: boolean;
            channel_order: components["schemas"]["Channel"][];
            push: {
                /** @description VAPID key; null when web push is not set up on the server. */
                public_key: string | null;
                /** @description Browsers registered. */
                subscriptions: number;
            };
            telegram: {
                linked: boolean;
            };
            calendar: {
                active: boolean;
            };
            /** @description F15-R18. When the learner usually studies; null when there is nothing to suggest. Accepting it saves `reminder_time` through the identity settings. */
            suggested_reminder_time: string | null;
        };
        NotificationSettingsInput: {
            groups?: components["schemas"]["NotificationGroupSetting"][];
            quiet_start?: string;
            quiet_end?: string;
            report_email?: boolean;
        };
        /** @description One change made offline; `op_id` makes it count once. */
        SyncOp: components["schemas"]["SyncCardCreate"] | components["schemas"]["SyncCardEdit"] | components["schemas"]["SyncCardDelete"] | components["schemas"]["SyncGrammarAnswer"];
        SyncCardCreate: {
            /** @constant */
            op: "card_create";
            /** Format: uuid */
            op_id: string;
            /** Format: date-time */
            at: string;
            /**
             * Format: uuid
             * @description UUIDv7 chosen by the client; the new card takes it, so later ops of this or a later batch may refer to it. An id already used by any record is rejected as `INVALID`.
             */
            card_id: string;
            card: components["schemas"]["CreateCardRequest"];
        };
        SyncCardEdit: {
            /** @constant */
            op: "card_edit";
            /** Format: uuid */
            op_id: string;
            /** Format: date-time */
            at: string;
            /** Format: uuid */
            card_id: string;
            edits: components["schemas"]["CardEditOp"][];
        };
        SyncCardDelete: {
            /** @constant */
            op: "card_delete";
            /** Format: uuid */
            op_id: string;
            /** Format: date-time */
            at: string;
            /** Format: uuid */
            card_id: string;
            base_revision: number;
        };
        SyncGrammarAnswer: {
            /** @constant */
            op: "grammar_answer";
            /** Format: uuid */
            op_id: string;
            /** Format: date-time */
            at: string;
            /** Format: uuid */
            exercise_id: string;
            value: components["schemas"]["GrammarAnswerValue"];
        };
        /** @description Every `op_id` sent is in exactly one of `applied`, `duplicates` and `rejected`. An op with a conflict was processed, so it is in `applied`. For a duplicate, its `merged` and `conflicts` entries are answered again, as the first answer may have been lost. */
        SyncResult: {
            applied: string[];
            duplicates: string[];
            conflicts: {
                /** Format: uuid */
                op_id: string;
                /** Format: uuid */
                card_id: string;
                /** @enum {string} */
                kind: "field" | "deleted_but_edited";
                fields: components["schemas"]["CardConflict"][];
            }[];
            rejected: {
                /** Format: uuid */
                op_id: string;
                /** @enum {string} */
                code: "FUTURE_TIME" | "NOT_FOUND" | "INVALID";
            }[];
            /** @description New cards whose meaning already had a card. Later `card_edit` ops that name `card_id` apply to `merged_into`. A later `card_delete` that names it deletes nothing, because the card learnt before stays; the op is in `applied`. */
            merged: {
                /** Format: uuid */
                op_id: string;
                /** Format: uuid */
                card_id: string;
                /** Format: uuid */
                merged_into: string;
            }[];
        };
        SyncChange: {
            /** @constant */
            kind: "card_upserted";
            card: components["schemas"]["Card"];
        } | {
            /** @constant */
            kind: "card_deleted";
            /** Format: uuid */
            card_id: string;
        };
        /** @description An exercise with its answers, for practice without a network. */
        OfflineExercise: {
            /** Format: uuid */
            exercise_id: string;
            kind: components["schemas"]["ExerciseKind"];
            instruction: components["schemas"]["LocalizedText"];
            text: string | null;
            /** @description Only for `choose_answer`, else empty. */
            options: string[];
            /** @description Only for `reorder`, else empty. */
            pieces: string[];
            origin: components["schemas"]["ContentOrigin"];
            accepted: string[];
            explanation: components["schemas"]["LocalizedText"] | null;
        };
        SyncPack: {
            /** Format: date-time */
            generated_at: string;
            /** @description Give it as `since` to `getSyncChanges`. */
            cursor: string;
            cards: components["schemas"]["Card"][];
            grammar: {
                topic_code: components["schemas"]["TopicCode"];
                lesson: components["schemas"]["GrammarLesson"];
                exercises: components["schemas"]["OfflineExercise"][];
            }[];
            errors: components["schemas"]["ErrorPatternDetail"][];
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
        /** @description The card. */
        CardId: string;
        /** @description The import preview. */
        ImportId: string;
        /** @description The deck. */
        DeckId: string;
        /** @description The game. */
        GameKindPath: components["schemas"]["GameKind"];
        /** @description The collocation. */
        CollocationId: string;
        /** @description The collocation session. */
        CollocationSessionId: string;
        /** @description The grammar topic. */
        TopicCodePath: components["schemas"]["TopicCode"];
        /** @description The grammar session. */
        GrammarSessionId: string;
        /** @description The grammar answer. */
        GrammarAnswerId: string;
        /** @description The exercise. */
        ExerciseId: string;
        /** @description The item of today's session. */
        DailyItemId: string;
        /** @description The listening session. */
        GuidedSessionId: string;
        /** @description `step_up_token` of `stepUp`, valid for 5 minutes. */
        StepUp: string;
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
    lookupWord: {
        parameters: {
            query: {
                /** @description The word, or a Vietnamese word. */
                q: string;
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
                     *       "query": "curator",
                     *       "entries": [
                     *         {
                     *           "headword": "curator",
                     *           "pos": "noun",
                     *           "ipa_uk": "kjʊəˈreɪtə",
                     *           "ipa_us": "ˈkjʊreɪtər",
                     *           "senses": [
                     *             {
                     *               "sense_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0a01",
                     *               "meaning": {
                     *                 "vi": null,
                     *                 "en": "a person who looks after a museum collection"
                     *               },
                     *               "examples": [
                     *                 "The curator opened the new gallery."
                     *               ],
                     *               "cefr": "C1"
                     *             }
                     *           ],
                     *           "word_family": [
                     *             "curate",
                     *             "curation"
                     *           ],
                     *           "cambridge_url": "https://dictionary.cambridge.org/dictionary/english/curator"
                     *         }
                     *       ],
                     *       "suggestions": [],
                     *       "attribution": [
                     *         {
                     *           "source": "Example Open Dictionary",
                     *           "licence": "CC BY-SA 4.0",
                     *           "url": "https://dictionary.example.test/licence"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["DictionaryLookup"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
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
    listCards: {
        parameters: {
            query?: {
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description Opaque cursor of the previous page (`next_cursor`). */
                cursor?: components["parameters"]["Cursor"];
                /** @description Only cards whose headword matches. */
                q?: string;
                /** @description Only this state. */
                state?: components["schemas"]["CardState"];
                /** @description Only cards of this deck. */
                deck_id?: string;
                /** @description Only cards whose word was not found, or only the others. */
                needs_check?: boolean;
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
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *           "headword": "curator",
                     *           "pos": "noun",
                     *           "meaning": {
                     *             "vi": null,
                     *             "en": "a person who looks after a museum collection"
                     *           },
                     *           "state": "active",
                     *           "stage": "learning",
                     *           "needs_check": false,
                     *           "memories": [
                     *             {
                     *               "memory": "read",
                     *               "enabled": true,
                     *               "due_at": "2026-12-19T01:10:00Z",
                     *               "reps": 2,
                     *               "lapses": 0
                     *             },
                     *             {
                     *               "memory": "listen",
                     *               "enabled": true,
                     *               "due_at": "2026-12-17T01:10:00Z",
                     *               "reps": 1,
                     *               "lapses": 1
                     *             },
                     *             {
                     *               "memory": "use",
                     *               "enabled": false,
                     *               "due_at": null,
                     *               "reps": 0,
                     *               "lapses": 0
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["CardPage"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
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
    createCard: {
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
                 *       "headword": "curator",
                 *       "context": {
                 *         "sentence": "The curator opened the new gallery.",
                 *         "source_kind": "manual"
                 *       }
                 *     }
                 */
                "application/json": components["schemas"]["CreateCardRequest"];
            };
        };
        responses: {
            /** @description The same meaning already had a card; the context was added to it. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "card": {
                     *         "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *         "headword": "curator",
                     *         "pos": "noun",
                     *         "meaning": {
                     *           "vi": null,
                     *           "en": "a person who looks after a museum collection"
                     *         },
                     *         "state": "active",
                     *         "stage": "learning",
                     *         "needs_check": false,
                     *         "memories": [
                     *           {
                     *             "memory": "read",
                     *             "enabled": true,
                     *             "due_at": "2026-12-19T01:10:00Z",
                     *             "reps": 2,
                     *             "lapses": 0
                     *           },
                     *           {
                     *             "memory": "listen",
                     *             "enabled": true,
                     *             "due_at": "2026-12-17T01:10:00Z",
                     *             "reps": 1,
                     *             "lapses": 1
                     *           },
                     *           {
                     *             "memory": "use",
                     *             "enabled": false,
                     *             "due_at": null,
                     *             "reps": 0,
                     *             "lapses": 0
                     *           }
                     *         ],
                     *         "ipa_uk": "kjʊəˈreɪtə",
                     *         "ipa_us": "ˈkjʊreɪtər",
                     *         "word_family": [
                     *           "curate"
                     *         ],
                     *         "paraphrases": [
                     *           "keeper"
                     *         ],
                     *         "collocations": [
                     *           "museum curator"
                     *         ],
                     *         "topic": "culture",
                     *         "cefr": "C1",
                     *         "note": null,
                     *         "image_url": null,
                     *         "audio_uk_url": null,
                     *         "audio_us_url": null,
                     *         "contexts": [
                     *           {
                     *             "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b02",
                     *             "sentence": "The curator opened the new gallery.",
                     *             "source_kind": "manual",
                     *             "section_id": null,
                     *             "attempt_id": null,
                     *             "created_at": "2026-12-16T01:10:00Z"
                     *           }
                     *         ],
                     *         "fields": [
                     *           {
                     *             "field": "meaning_vi",
                     *             "source": "ai",
                     *             "revision": 1,
                     *             "can_restore": false
                     *           }
                     *         ],
                     *         "cambridge_checked_at": null,
                     *         "autofill": "idle",
                     *         "revision": 3,
                     *         "created_at": "2026-12-16T01:10:00Z",
                     *         "updated_at": "2026-12-16T01:10:00Z"
                     *       },
                     *       "merged_into": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01"
                     *     }
                     */
                    "application/json": components["schemas"]["CardMerged"];
                };
            };
            /** @description The card was made. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *       "headword": "curator",
                     *       "pos": "noun",
                     *       "meaning": {
                     *         "vi": null,
                     *         "en": "a person who looks after a museum collection"
                     *       },
                     *       "state": "active",
                     *       "stage": "learning",
                     *       "needs_check": false,
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": "2026-12-19T01:10:00Z",
                     *           "reps": 2,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": true,
                     *           "due_at": "2026-12-17T01:10:00Z",
                     *           "reps": 1,
                     *           "lapses": 1
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "ipa_uk": "kjʊəˈreɪtə",
                     *       "ipa_us": "ˈkjʊreɪtər",
                     *       "word_family": [
                     *         "curate"
                     *       ],
                     *       "paraphrases": [
                     *         "keeper"
                     *       ],
                     *       "collocations": [
                     *         "museum curator"
                     *       ],
                     *       "topic": "culture",
                     *       "cefr": "C1",
                     *       "note": null,
                     *       "image_url": null,
                     *       "audio_uk_url": null,
                     *       "audio_us_url": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b02",
                     *           "sentence": "The curator opened the new gallery.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-16T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "source": "ai",
                     *           "revision": 1,
                     *           "can_restore": false
                     *         }
                     *       ],
                     *       "cambridge_checked_at": null,
                     *       "autofill": "idle",
                     *       "revision": 3,
                     *       "created_at": "2026-12-16T01:10:00Z",
                     *       "updated_at": "2026-12-16T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Card"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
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
    getCard: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *       "headword": "curator",
                     *       "pos": "noun",
                     *       "meaning": {
                     *         "vi": null,
                     *         "en": "a person who looks after a museum collection"
                     *       },
                     *       "state": "active",
                     *       "stage": "learning",
                     *       "needs_check": false,
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": "2026-12-19T01:10:00Z",
                     *           "reps": 2,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": true,
                     *           "due_at": "2026-12-17T01:10:00Z",
                     *           "reps": 1,
                     *           "lapses": 1
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "ipa_uk": "kjʊəˈreɪtə",
                     *       "ipa_us": "ˈkjʊreɪtər",
                     *       "word_family": [
                     *         "curate"
                     *       ],
                     *       "paraphrases": [
                     *         "keeper"
                     *       ],
                     *       "collocations": [
                     *         "museum curator"
                     *       ],
                     *       "topic": "culture",
                     *       "cefr": "C1",
                     *       "note": null,
                     *       "image_url": null,
                     *       "audio_uk_url": null,
                     *       "audio_us_url": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b02",
                     *           "sentence": "The curator opened the new gallery.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-16T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "source": "ai",
                     *           "revision": 1,
                     *           "can_restore": false
                     *         }
                     *       ],
                     *       "cambridge_checked_at": null,
                     *       "autofill": "idle",
                     *       "revision": 3,
                     *       "created_at": "2026-12-16T01:10:00Z",
                     *       "updated_at": "2026-12-16T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Card"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS). */
            409: {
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
    deleteCard: {
        parameters: {
            query: {
                /** @description The card revision the learner saw. */
                revision: number;
            };
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes DELETED_BUT_EDITED). */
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
    updateCard: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "ops": [
                 *         {
                 *           "field": "note",
                 *           "base_revision": 0,
                 *           "value": "Heard in a museum talk."
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["UpdateCardRequest"];
            };
        };
        responses: {
            /** @description The edits that are not in `conflicts` were applied. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "card": {
                     *         "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *         "headword": "curator",
                     *         "pos": "noun",
                     *         "meaning": {
                     *           "vi": null,
                     *           "en": "a person who looks after a museum collection"
                     *         },
                     *         "state": "active",
                     *         "stage": "learning",
                     *         "needs_check": false,
                     *         "memories": [
                     *           {
                     *             "memory": "read",
                     *             "enabled": true,
                     *             "due_at": "2026-12-19T01:10:00Z",
                     *             "reps": 2,
                     *             "lapses": 0
                     *           },
                     *           {
                     *             "memory": "listen",
                     *             "enabled": true,
                     *             "due_at": "2026-12-17T01:10:00Z",
                     *             "reps": 1,
                     *             "lapses": 1
                     *           },
                     *           {
                     *             "memory": "use",
                     *             "enabled": false,
                     *             "due_at": null,
                     *             "reps": 0,
                     *             "lapses": 0
                     *           }
                     *         ],
                     *         "ipa_uk": "kjʊəˈreɪtə",
                     *         "ipa_us": "ˈkjʊreɪtər",
                     *         "word_family": [
                     *           "curate"
                     *         ],
                     *         "paraphrases": [
                     *           "keeper"
                     *         ],
                     *         "collocations": [
                     *           "museum curator"
                     *         ],
                     *         "topic": "culture",
                     *         "cefr": "C1",
                     *         "note": null,
                     *         "image_url": null,
                     *         "audio_uk_url": null,
                     *         "audio_us_url": null,
                     *         "contexts": [
                     *           {
                     *             "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b02",
                     *             "sentence": "The curator opened the new gallery.",
                     *             "source_kind": "manual",
                     *             "section_id": null,
                     *             "attempt_id": null,
                     *             "created_at": "2026-12-16T01:10:00Z"
                     *           }
                     *         ],
                     *         "fields": [
                     *           {
                     *             "field": "meaning_vi",
                     *             "source": "ai",
                     *             "revision": 1,
                     *             "can_restore": false
                     *           }
                     *         ],
                     *         "cambridge_checked_at": null,
                     *         "autofill": "idle",
                     *         "revision": 3,
                     *         "created_at": "2026-12-16T01:10:00Z",
                     *         "updated_at": "2026-12-16T01:10:00Z"
                     *       },
                     *       "conflicts": [
                     *         {
                     *           "field": "note",
                     *           "current_revision": 4
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["CardUpdateResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS, DELETED_BUT_EDITED). */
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
    restoreCard: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *       "headword": "curator",
                     *       "pos": "noun",
                     *       "meaning": {
                     *         "vi": null,
                     *         "en": "a person who looks after a museum collection"
                     *       },
                     *       "state": "active",
                     *       "stage": "learning",
                     *       "needs_check": false,
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": "2026-12-19T01:10:00Z",
                     *           "reps": 2,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": true,
                     *           "due_at": "2026-12-17T01:10:00Z",
                     *           "reps": 1,
                     *           "lapses": 1
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "ipa_uk": "kjʊəˈreɪtə",
                     *       "ipa_us": "ˈkjʊreɪtər",
                     *       "word_family": [
                     *         "curate"
                     *       ],
                     *       "paraphrases": [
                     *         "keeper"
                     *       ],
                     *       "collocations": [
                     *         "museum curator"
                     *       ],
                     *       "topic": "culture",
                     *       "cefr": "C1",
                     *       "note": null,
                     *       "image_url": null,
                     *       "audio_uk_url": null,
                     *       "audio_us_url": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b02",
                     *           "sentence": "The curator opened the new gallery.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-16T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "source": "ai",
                     *           "revision": 1,
                     *           "can_restore": false
                     *         }
                     *       ],
                     *       "cambridge_checked_at": null,
                     *       "autofill": "idle",
                     *       "revision": 3,
                     *       "created_at": "2026-12-16T01:10:00Z",
                     *       "updated_at": "2026-12-16T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Card"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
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
    addCardContext: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "sentence": "The curator opened the new gallery.",
                 *       "source_kind": "listening",
                 *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                 *       "start_ms": 12400,
                 *       "end_ms": 15100
                 *     }
                 */
                "application/json": components["schemas"]["CardContextInput"];
            };
        };
        responses: {
            /** @description The sentence was saved. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *       "headword": "curator",
                     *       "pos": "noun",
                     *       "meaning": {
                     *         "vi": null,
                     *         "en": "a person who looks after a museum collection"
                     *       },
                     *       "state": "active",
                     *       "stage": "learning",
                     *       "needs_check": false,
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": "2026-12-19T01:10:00Z",
                     *           "reps": 2,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": true,
                     *           "due_at": "2026-12-17T01:10:00Z",
                     *           "reps": 1,
                     *           "lapses": 1
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "ipa_uk": "kjʊəˈreɪtə",
                     *       "ipa_us": "ˈkjʊreɪtər",
                     *       "word_family": [
                     *         "curate"
                     *       ],
                     *       "paraphrases": [
                     *         "keeper"
                     *       ],
                     *       "collocations": [
                     *         "museum curator"
                     *       ],
                     *       "topic": "culture",
                     *       "cefr": "C1",
                     *       "note": null,
                     *       "image_url": null,
                     *       "audio_uk_url": null,
                     *       "audio_us_url": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b02",
                     *           "sentence": "The curator opened the new gallery.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-16T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "source": "ai",
                     *           "revision": 1,
                     *           "can_restore": false
                     *         }
                     *       ],
                     *       "cambridge_checked_at": null,
                     *       "autofill": "idle",
                     *       "revision": 3,
                     *       "created_at": "2026-12-16T01:10:00Z",
                     *       "updated_at": "2026-12-16T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Card"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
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
    setCardState: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "state": "suspended"
                 *     }
                 */
                "application/json": components["schemas"]["SetCardStateRequest"];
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *       "headword": "curator",
                     *       "pos": "noun",
                     *       "meaning": {
                     *         "vi": null,
                     *         "en": "a person who looks after a museum collection"
                     *       },
                     *       "state": "active",
                     *       "stage": "learning",
                     *       "needs_check": false,
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": "2026-12-19T01:10:00Z",
                     *           "reps": 2,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": true,
                     *           "due_at": "2026-12-17T01:10:00Z",
                     *           "reps": 1,
                     *           "lapses": 1
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "ipa_uk": "kjʊəˈreɪtə",
                     *       "ipa_us": "ˈkjʊreɪtər",
                     *       "word_family": [
                     *         "curate"
                     *       ],
                     *       "paraphrases": [
                     *         "keeper"
                     *       ],
                     *       "collocations": [
                     *         "museum curator"
                     *       ],
                     *       "topic": "culture",
                     *       "cefr": "C1",
                     *       "note": null,
                     *       "image_url": null,
                     *       "audio_uk_url": null,
                     *       "audio_us_url": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b02",
                     *           "sentence": "The curator opened the new gallery.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-16T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "source": "ai",
                     *           "revision": 1,
                     *           "can_restore": false
                     *         }
                     *       ],
                     *       "cambridge_checked_at": null,
                     *       "autofill": "idle",
                     *       "revision": 3,
                     *       "created_at": "2026-12-16T01:10:00Z",
                     *       "updated_at": "2026-12-16T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Card"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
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
    verifyCardWithCambridge: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "verified": true
                 *     }
                 */
                "application/json": components["schemas"]["VerifyCardRequest"];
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *       "headword": "curator",
                     *       "pos": "noun",
                     *       "meaning": {
                     *         "vi": null,
                     *         "en": "a person who looks after a museum collection"
                     *       },
                     *       "state": "active",
                     *       "stage": "learning",
                     *       "needs_check": false,
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": "2026-12-19T01:10:00Z",
                     *           "reps": 2,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": true,
                     *           "due_at": "2026-12-17T01:10:00Z",
                     *           "reps": 1,
                     *           "lapses": 1
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "ipa_uk": "kjʊəˈreɪtə",
                     *       "ipa_us": "ˈkjʊreɪtər",
                     *       "word_family": [
                     *         "curate"
                     *       ],
                     *       "paraphrases": [
                     *         "keeper"
                     *       ],
                     *       "collocations": [
                     *         "museum curator"
                     *       ],
                     *       "topic": "culture",
                     *       "cefr": "C1",
                     *       "note": null,
                     *       "image_url": null,
                     *       "audio_uk_url": null,
                     *       "audio_us_url": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b02",
                     *           "sentence": "The curator opened the new gallery.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-16T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "source": "ai",
                     *           "revision": 1,
                     *           "can_restore": false
                     *         }
                     *       ],
                     *       "cambridge_checked_at": null,
                     *       "autofill": "idle",
                     *       "revision": 3,
                     *       "created_at": "2026-12-16T01:10:00Z",
                     *       "updated_at": "2026-12-16T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Card"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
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
    autofillCard: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The request was accepted. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "state": "pending"
                     *     }
                     */
                    "application/json": components["schemas"]["AutofillAccepted"];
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
    getCardClips: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The card. */
                card_id: components["parameters"]["CardId"];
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
                     *       "items": [
                     *         {
                     *           "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *           "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e02",
                     *           "sentence_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e03",
                     *           "test_title": "Museum visit",
                     *           "text": "The curator opened the new gallery.",
                     *           "accent": "british",
                     *           "audio_url": "https://media.example.test/audio/part1.mp3?sig=abc",
                     *           "expires_at": "2026-12-16T01:10:00Z",
                     *           "start_ms": 12400,
                     *           "end_ms": 15100
                     *         }
                     *       ],
                     *       "youglish_allowed": true
                     *     }
                     */
                    "application/json": components["schemas"]["CardClips"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS). */
            409: {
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
    previewCardImport: {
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
                 *       "kind": "paste",
                 *       "text": "curator"
                 *     }
                 */
                "application/json": components["schemas"]["CardImportRequest"];
            };
        };
        responses: {
            /** @description The preview. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "import_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0f01",
                     *       "expires_at": "2026-12-17T01:10:00Z",
                     *       "new_count": 1,
                     *       "dup_count": 0,
                     *       "error_count": 0,
                     *       "rows": [
                     *         {
                     *           "n": 1,
                     *           "headword": "curator",
                     *           "meaning_vi": null,
                     *           "status": "new",
                     *           "code": null
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["CardImportPreview"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The list is too large (code TOO_LARGE). */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The list cannot be used (codes TOO_MANY_ROWS, BAD_FILE, or VALIDATION_FAILED). */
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
    commitCardImport: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The import preview. */
                import_id: components["parameters"]["ImportId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "skip_rows": [
                 *         2
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["CommitCardImportRequest"];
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
                     *       "created": 1,
                     *       "merged": 0,
                     *       "skipped": 0
                     *     }
                     */
                    "application/json": components["schemas"]["CardImportResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes ALREADY_COMMITTED, IMPORT_EXPIRED). */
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
    getReviewQueue: {
        parameters: {
            query?: {
                /** @description Time the learner has. */
                minutes?: number;
                /** @description Offer games, not only flashcards. */
                games?: boolean;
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
                     *           "card_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *           "memory": "listen",
                     *           "is_new": false,
                     *           "game": "catch_sound",
                     *           "face": {
                     *             "headword": "curator",
                     *             "pos": "noun",
                     *             "ipa_uk": "kjʊəˈreɪtə",
                     *             "ipa_us": "ˈkjʊreɪtər",
                     *             "meaning": {
                     *               "vi": null,
                     *               "en": "a person who looks after a museum collection"
                     *             },
                     *             "sentence": "The curator opened the new gallery.",
                     *             "audio_uk_url": "https://media.example.test/words/curator-uk.mp3?sig=abc",
                     *             "audio_us_url": null,
                     *             "image_url": null,
                     *             "ai_fields": [
                     *               "meaning_vi"
                     *             ]
                     *           },
                     *           "next_due": {
                     *             "again": "2026-12-16T01:20:00Z",
                     *             "hard": "2026-12-17T01:10:00Z",
                     *             "good": "2026-12-20T01:10:00Z",
                     *             "easy": "2026-12-26T01:10:00Z"
                     *           },
                     *           "choices": [
                     *             {
                     *               "text": "curator",
                     *               "correct": true
                     *             },
                     *             {
                     *               "text": "creator",
                     *               "correct": false
                     *             },
                     *             {
                     *               "text": "crater",
                     *               "correct": false
                     *             },
                     *             {
                     *               "text": "carrier",
                     *               "correct": false
                     *             }
                     *           ],
                     *           "synonyms": []
                     *         }
                     *       ],
                     *       "new_count": 3,
                     *       "due_count": 18,
                     *       "spread_days": 0,
                     *       "estimated_minutes": 9
                     *     }
                     */
                    "application/json": components["schemas"]["ReviewQueue"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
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
    syncReviews: {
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
                 *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0c01",
                 *           "card_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                 *           "memory": "listen",
                 *           "game": "catch_sound",
                 *           "rating": "good",
                 *           "elapsed_ms": 3100,
                 *           "reviewed_at": "2026-12-16T01:10:00Z"
                 *         },
                 *         {
                 *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0c02",
                 *           "undo_op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0c01",
                 *           "reviewed_at": "2026-12-16T01:10:05Z"
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["SyncReviewsRequest"];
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
                     *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0c01",
                     *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0c02"
                     *       ],
                     *       "duplicates": [],
                     *       "rejected": [],
                     *       "states": [
                     *         {
                     *           "card_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *           "memory": "listen",
                     *           "due_at": "2026-12-17T01:10:00Z"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SyncReviewsResult"];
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
    listDecks: {
        parameters: {
            query?: {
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
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0d01",
                     *           "title": "Museum words",
                     *           "kind": "user",
                     *           "visibility": "private",
                     *           "word_count": 12,
                     *           "in_my_cards_count": 3
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["DeckPage"];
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
    createDeck: {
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
                 *       "title": "Museum words"
                 *     }
                 */
                "application/json": components["schemas"]["CreateDeckRequest"];
            };
        };
        responses: {
            /** @description The deck was made. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0d01",
                     *       "title": "Museum words",
                     *       "kind": "user",
                     *       "visibility": "private",
                     *       "word_count": 12,
                     *       "in_my_cards_count": 3
                     *     }
                     */
                    "application/json": components["schemas"]["DeckSummary"];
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
    getDeck: {
        parameters: {
            query?: {
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description Opaque cursor of the previous page (`next_cursor`). */
                cursor?: components["parameters"]["Cursor"];
            };
            header?: never;
            path: {
                /** @description The deck. */
                deck_id: components["parameters"]["DeckId"];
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
                     *       "deck": {
                     *         "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0d01",
                     *         "title": "Museum words",
                     *         "kind": "user",
                     *         "visibility": "private",
                     *         "word_count": 12,
                     *         "in_my_cards_count": 3
                     *       },
                     *       "items": [
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0d02",
                     *           "headword": "curator",
                     *           "pos": "noun",
                     *           "meaning": {
                     *             "vi": null,
                     *             "en": "a person who looks after a museum collection"
                     *           },
                     *           "card_id": null
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["DeckDetail"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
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
    deleteDeck: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The deck. */
                deck_id: components["parameters"]["DeckId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes SYSTEM_DECK). */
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
    updateDeck: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The deck. */
                deck_id: components["parameters"]["DeckId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "title": "Museum and gallery words"
                 *     }
                 */
                "application/json": components["schemas"]["UpdateDeckRequest"];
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0d01",
                     *       "title": "Museum words",
                     *       "kind": "user",
                     *       "visibility": "private",
                     *       "word_count": 12,
                     *       "in_my_cards_count": 3
                     *     }
                     */
                    "application/json": components["schemas"]["DeckSummary"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes SYSTEM_DECK). */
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
    addDeckCards: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The deck. */
                deck_id: components["parameters"]["DeckId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "item_ids": [
                 *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0d02"
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["AddDeckCardsRequest"];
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
                     *       "added": 9,
                     *       "already_had": 3
                     *     }
                     */
                    "application/json": components["schemas"]["AddDeckCardsResult"];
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
    startGameRound: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The game. */
                kind: components["parameters"]["GameKindPath"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "size": 8
                 *     }
                 */
                "application/json": components["schemas"]["StartGameRoundRequest"];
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
                     *       "items": [
                     *         {
                     *           "card_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0b01",
                     *           "memory": "listen",
                     *           "headword": "curator",
                     *           "pos": "noun",
                     *           "meaning": {
                     *             "vi": null,
                     *             "en": "a person who looks after a museum collection"
                     *           },
                     *           "ipa_uk": "kjʊəˈreɪtə",
                     *           "ipa_us": null,
                     *           "sentence": null,
                     *           "audio_uk_url": "https://media.example.test/words/curator-uk.mp3?sig=abc",
                     *           "audio_us_url": null,
                     *           "choices": [
                     *             {
                     *               "text": "curator",
                     *               "correct": true
                     *             },
                     *             {
                     *               "text": "creator",
                     *               "correct": false
                     *             },
                     *             {
                     *               "text": "curtain",
                     *               "correct": false
                     *             },
                     *             {
                     *               "text": "cursor",
                     *               "correct": false
                     *             }
                     *           ],
                     *           "synonyms": []
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["GameRound"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description Too few cards for this game (code NOT_ENOUGH_CARDS). */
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
    getVocabProgress: {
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
                     *       "states": {
                     *         "new": 10,
                     *         "learning": 8,
                     *         "review": 40,
                     *         "known": 5,
                     *         "suspended": 1
                     *       },
                     *       "retention_30d": {
                     *         "reviews": 120,
                     *         "rate": 0.86
                     *       },
                     *       "by_memory": [
                     *         {
                     *           "memory": "listen",
                     *           "due_count": 6,
                     *           "reviews_30d": 12,
                     *           "rate": null
                     *         }
                     *       ],
                     *       "read_not_heard_count": 4,
                     *       "weak_topics": [
                     *         {
                     *           "topic": "culture",
                     *           "reviews": 34,
                     *           "rate": 0.7
                     *         }
                     *       ],
                     *       "forecast": [
                     *         {
                     *           "date": "2026-12-16",
                     *           "due_count": 18
                     *         },
                     *         {
                     *           "date": "2026-12-17",
                     *           "due_count": 17
                     *         },
                     *         {
                     *           "date": "2026-12-18",
                     *           "due_count": 16
                     *         },
                     *         {
                     *           "date": "2026-12-19",
                     *           "due_count": 15
                     *         },
                     *         {
                     *           "date": "2026-12-20",
                     *           "due_count": 14
                     *         },
                     *         {
                     *           "date": "2026-12-21",
                     *           "due_count": 13
                     *         },
                     *         {
                     *           "date": "2026-12-22",
                     *           "due_count": 12
                     *         },
                     *         {
                     *           "date": "2026-12-23",
                     *           "due_count": 11
                     *         },
                     *         {
                     *           "date": "2026-12-24",
                     *           "due_count": 10
                     *         },
                     *         {
                     *           "date": "2026-12-25",
                     *           "due_count": 9
                     *         },
                     *         {
                     *           "date": "2026-12-26",
                     *           "due_count": 8
                     *         },
                     *         {
                     *           "date": "2026-12-27",
                     *           "due_count": 7
                     *         },
                     *         {
                     *           "date": "2026-12-28",
                     *           "due_count": 6
                     *         },
                     *         {
                     *           "date": "2026-12-29",
                     *           "due_count": 5
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["VocabProgress"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listCollocations: {
        parameters: {
            query?: {
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description Opaque cursor of the previous page (`next_cursor`). */
                cursor?: components["parameters"]["Cursor"];
                /** @description Only phrases that hold this text. */
                q?: string;
                /** @description Only this state. */
                state?: components["schemas"]["CardState"];
                /** @description Only this pattern. */
                pattern?: components["schemas"]["CollocationPattern"];
                /** @description Only phrases that match Vietnamese this way. */
                l1_match?: components["schemas"]["L1Match"];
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
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *           "phrase": "make progress",
                     *           "pattern": "verb_noun",
                     *           "meaning": {
                     *             "vi": "tiến lên",
                     *             "en": null
                     *           },
                     *           "topic": "education",
                     *           "register": "neutral",
                     *           "l1_match": "different",
                     *           "state": "active",
                     *           "stage": "new",
                     *           "step": "notice",
                     *           "source": "manual",
                     *           "memories": [
                     *             {
                     *               "memory": "read",
                     *               "enabled": true,
                     *               "due_at": null,
                     *               "reps": 0,
                     *               "lapses": 0
                     *             },
                     *             {
                     *               "memory": "listen",
                     *               "enabled": false,
                     *               "due_at": null,
                     *               "reps": 0,
                     *               "lapses": 0
                     *             },
                     *             {
                     *               "memory": "use",
                     *               "enabled": true,
                     *               "due_at": null,
                     *               "reps": 0,
                     *               "lapses": 0
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["CollocationPage"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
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
    createCollocation: {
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
                 *       "phrase": "make progress",
                 *       "pattern": "verb_noun",
                 *       "meaning_vi": "tiến lên",
                 *       "example": "We made good progress today.",
                 *       "l1_match": "different",
                 *       "wrong_pairing": "do progress"
                 *     }
                 */
                "application/json": components["schemas"]["CreateCollocationRequest"];
            };
        };
        responses: {
            /** @description The phrase already had a card; the example was added to it. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "collocation": {
                     *         "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *         "phrase": "make progress",
                     *         "pattern": "verb_noun",
                     *         "meaning": {
                     *           "vi": "tiến lên",
                     *           "en": null
                     *         },
                     *         "topic": "education",
                     *         "register": "neutral",
                     *         "l1_match": "different",
                     *         "state": "active",
                     *         "stage": "new",
                     *         "step": "notice",
                     *         "source": "manual",
                     *         "memories": [
                     *           {
                     *             "memory": "read",
                     *             "enabled": true,
                     *             "due_at": null,
                     *             "reps": 0,
                     *             "lapses": 0
                     *           },
                     *           {
                     *             "memory": "listen",
                     *             "enabled": false,
                     *             "due_at": null,
                     *             "reps": 0,
                     *             "lapses": 0
                     *           },
                     *           {
                     *             "memory": "use",
                     *             "enabled": true,
                     *             "due_at": null,
                     *             "reps": 0,
                     *             "lapses": 0
                     *           }
                     *         ],
                     *         "wrong_pairing": "do progress",
                     *         "variants": [],
                     *         "note": null,
                     *         "contexts": [
                     *           {
                     *             "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e03",
                     *             "sentence": "We made good progress today.",
                     *             "source_kind": "manual",
                     *             "section_id": null,
                     *             "attempt_id": null,
                     *             "created_at": "2026-12-17T01:10:00Z"
                     *           }
                     *         ],
                     *         "fields": [
                     *           {
                     *             "field": "meaning_vi",
                     *             "revision": 0
                     *           }
                     *         ],
                     *         "revision": 1,
                     *         "created_at": "2026-12-17T01:10:00Z",
                     *         "updated_at": "2026-12-17T01:10:00Z"
                     *       },
                     *       "merged_into": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01"
                     *     }
                     */
                    "application/json": components["schemas"]["CollocationMerged"];
                };
            };
            /** @description The collocation was added. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *       "phrase": "make progress",
                     *       "pattern": "verb_noun",
                     *       "meaning": {
                     *         "vi": "tiến lên",
                     *         "en": null
                     *       },
                     *       "topic": "education",
                     *       "register": "neutral",
                     *       "l1_match": "different",
                     *       "state": "active",
                     *       "stage": "new",
                     *       "step": "notice",
                     *       "source": "manual",
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": true,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "wrong_pairing": "do progress",
                     *       "variants": [],
                     *       "note": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e03",
                     *           "sentence": "We made good progress today.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-17T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "revision": 0
                     *         }
                     *       ],
                     *       "revision": 1,
                     *       "created_at": "2026-12-17T01:10:00Z",
                     *       "updated_at": "2026-12-17T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Collocation"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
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
    listCollocationSuggestions: {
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
                     *       "pending": false,
                     *       "attribution": "DANTE (Lexical Computing), CC BY 4.0",
                     *       "items": [
                     *         {
                     *           "phrase": "raise awareness",
                     *           "pattern": "verb_noun",
                     *           "meaning_vi": "gây chú ý",
                     *           "l1_match": "same",
                     *           "evidence": "The campaign aims to raise awareness.",
                     *           "source_ref": {
                     *             "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e04",
                     *             "sentence_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e05"
                     *           },
                     *           "flags": []
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["CollocationSuggestions"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS). */
            409: {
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
    startCollocationSession: {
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
                 *       "limit": 10
                 *     }
                 */
                "application/json": components["schemas"]["StartCollocationSessionRequest"];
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e02",
                     *       "items": [
                     *         {
                     *           "collocation_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *           "step": "recall",
                     *           "is_new": true,
                     *           "pattern": "verb_noun",
                     *           "l1_match": "different",
                     *           "meaning": {
                     *             "vi": "tiến lên",
                     *             "en": null
                     *           },
                     *           "phrase": null,
                     *           "sentence": "We ____ good ____ today.",
                     *           "choices": []
                     *         }
                     *       ],
                     *       "new_count": 1,
                     *       "revisit_count": 0
                     *     }
                     */
                    "application/json": components["schemas"]["CollocationSession"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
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
    answerCollocationStep: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The collocation session. */
                session_id: components["parameters"]["CollocationSessionId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e06",
                 *       "collocation_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                 *       "step": "recall",
                 *       "value": "make progress",
                 *       "elapsed_ms": 4200
                 *     }
                 */
                "application/json": components["schemas"]["CollocationAnswerRequest"];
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
                     *       "correct": true,
                     *       "accepted": [
                     *         "make progress"
                     *       ],
                     *       "feedback": null,
                     *       "next": {
                     *         "collocation_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *         "step": "produce",
                     *         "is_new": true,
                     *         "pattern": "verb_noun",
                     *         "l1_match": "different",
                     *         "meaning": {
                     *           "vi": "tiến lên",
                     *           "en": null
                     *         },
                     *         "phrase": "make progress",
                     *         "sentence": null,
                     *         "choices": []
                     *       },
                     *       "session_done": false
                     *     }
                     */
                    "application/json": components["schemas"]["CollocationAnswerResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS, WRONG_STEP). */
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
    getCollocation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The collocation. */
                collocation_id: components["parameters"]["CollocationId"];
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *       "phrase": "make progress",
                     *       "pattern": "verb_noun",
                     *       "meaning": {
                     *         "vi": "tiến lên",
                     *         "en": null
                     *       },
                     *       "topic": "education",
                     *       "register": "neutral",
                     *       "l1_match": "different",
                     *       "state": "active",
                     *       "stage": "new",
                     *       "step": "notice",
                     *       "source": "manual",
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": true,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "wrong_pairing": "do progress",
                     *       "variants": [],
                     *       "note": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e03",
                     *           "sentence": "We made good progress today.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-17T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "revision": 0
                     *         }
                     *       ],
                     *       "revision": 1,
                     *       "created_at": "2026-12-17T01:10:00Z",
                     *       "updated_at": "2026-12-17T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Collocation"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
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
    deleteCollocation: {
        parameters: {
            query: {
                /** @description The revision the learner saw. */
                revision: number;
            };
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The collocation. */
                collocation_id: components["parameters"]["CollocationId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes DELETED_BUT_EDITED). */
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
    updateCollocation: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The collocation. */
                collocation_id: components["parameters"]["CollocationId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "ops": [
                 *         {
                 *           "field": "note",
                 *           "base_revision": 0,
                 *           "value": "From a podcast."
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["UpdateCollocationRequest"];
            };
        };
        responses: {
            /** @description The edits that are not in `conflicts` were applied. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "collocation": {
                     *         "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *         "phrase": "make progress",
                     *         "pattern": "verb_noun",
                     *         "meaning": {
                     *           "vi": "tiến lên",
                     *           "en": null
                     *         },
                     *         "topic": "education",
                     *         "register": "neutral",
                     *         "l1_match": "different",
                     *         "state": "active",
                     *         "stage": "new",
                     *         "step": "notice",
                     *         "source": "manual",
                     *         "memories": [
                     *           {
                     *             "memory": "read",
                     *             "enabled": true,
                     *             "due_at": null,
                     *             "reps": 0,
                     *             "lapses": 0
                     *           },
                     *           {
                     *             "memory": "listen",
                     *             "enabled": false,
                     *             "due_at": null,
                     *             "reps": 0,
                     *             "lapses": 0
                     *           },
                     *           {
                     *             "memory": "use",
                     *             "enabled": true,
                     *             "due_at": null,
                     *             "reps": 0,
                     *             "lapses": 0
                     *           }
                     *         ],
                     *         "wrong_pairing": "do progress",
                     *         "variants": [],
                     *         "note": null,
                     *         "contexts": [
                     *           {
                     *             "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e03",
                     *             "sentence": "We made good progress today.",
                     *             "source_kind": "manual",
                     *             "section_id": null,
                     *             "attempt_id": null,
                     *             "created_at": "2026-12-17T01:10:00Z"
                     *           }
                     *         ],
                     *         "fields": [
                     *           {
                     *             "field": "meaning_vi",
                     *             "revision": 0
                     *           }
                     *         ],
                     *         "revision": 1,
                     *         "created_at": "2026-12-17T01:10:00Z",
                     *         "updated_at": "2026-12-17T01:10:00Z"
                     *       },
                     *       "conflicts": [
                     *         {
                     *           "field": "note",
                     *           "current_revision": 2
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["CollocationUpdateResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS, DELETED_BUT_EDITED). */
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
    restoreCollocation: {
        parameters: {
            query?: never;
            header: {
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
            };
            path: {
                /** @description The collocation. */
                collocation_id: components["parameters"]["CollocationId"];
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *       "phrase": "make progress",
                     *       "pattern": "verb_noun",
                     *       "meaning": {
                     *         "vi": "tiến lên",
                     *         "en": null
                     *       },
                     *       "topic": "education",
                     *       "register": "neutral",
                     *       "l1_match": "different",
                     *       "state": "active",
                     *       "stage": "new",
                     *       "step": "notice",
                     *       "source": "manual",
                     *       "memories": [
                     *         {
                     *           "memory": "read",
                     *           "enabled": true,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "listen",
                     *           "enabled": false,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         },
                     *         {
                     *           "memory": "use",
                     *           "enabled": true,
                     *           "due_at": null,
                     *           "reps": 0,
                     *           "lapses": 0
                     *         }
                     *       ],
                     *       "wrong_pairing": "do progress",
                     *       "variants": [],
                     *       "note": null,
                     *       "contexts": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e03",
                     *           "sentence": "We made good progress today.",
                     *           "source_kind": "manual",
                     *           "section_id": null,
                     *           "attempt_id": null,
                     *           "created_at": "2026-12-17T01:10:00Z"
                     *         }
                     *       ],
                     *       "fields": [
                     *         {
                     *           "field": "meaning_vi",
                     *           "revision": 0
                     *         }
                     *       ],
                     *       "revision": 1,
                     *       "created_at": "2026-12-17T01:10:00Z",
                     *       "updated_at": "2026-12-17T01:10:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Collocation"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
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
    getCollocationProgress: {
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
                     *       "learning": 4,
                     *       "remembered": 2,
                     *       "used_in_writing": 0,
                     *       "wrong_pairs": [
                     *         {
                     *           "collocation_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0e01",
                     *           "phrase": "make progress",
                     *           "typed": "do progress",
                     *           "count": 3
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["CollocationProgress"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getGrammarToday: {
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
                     *           "kind": "repeated_error",
                     *           "topic_code": "GR-2-04",
                     *           "title": {
                     *             "vi": "(the topic title in Vietnamese)",
                     *             "en": "Articles: a, an, the"
                     *           },
                     *           "mastery": "learning",
                     *           "minutes": 10,
                     *           "reason": {
                     *             "code": "REPEATED_ERROR",
                     *             "params": {
                     *               "count": 3,
                     *               "days": 7,
                     *               "error_code": "ART-01"
                     *             }
                     *           }
                     *         }
                     *       ],
                     *       "resume": {
                     *         "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4001",
                     *         "topic_code": "GR-2-04",
                     *         "step": "practice"
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarToday"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listGrammarTopics: {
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
                     *       "order_mode": "map",
                     *       "items": [
                     *         {
                     *           "code": "GR-2-04",
                     *           "level": 2,
                     *           "title": {
                     *             "vi": "(the topic title in Vietnamese)",
                     *             "en": "Articles: a, an, the"
                     *           },
                     *           "error_codes": [
                     *             "ART-01"
                     *           ],
                     *           "prerequisites": [
                     *             "GR-1-01"
                     *           ],
                     *           "available": true,
                     *           "mastery": "learning",
                     *           "next_review_at": "2026-12-19T02:00:00Z"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": {
                        order_mode: components["schemas"]["TopicOrderMode"];
                        items: components["schemas"]["GrammarTopicSummary"][];
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    setGrammarOrder: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "mode": "errors_first"
                 *     }
                 */
                "application/json": components["schemas"]["SetGrammarOrderRequest"];
            };
        };
        responses: {
            /** @description The order now in use. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "mode": "errors_first",
                     *       "topic_codes": [
                     *         "GR-2-04",
                     *         "GR-1-01"
                     *       ]
                     *     }
                     */
                    "application/json": {
                        mode: components["schemas"]["TopicOrderMode"];
                        topic_codes: components["schemas"]["TopicCode"][];
                    };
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
    getGrammarLesson: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The grammar topic. */
                topic_code: components["parameters"]["TopicCodePath"];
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
                     *       "topic_code": "GR-2-04",
                     *       "version": 1,
                     *       "level": 2,
                     *       "title": {
                     *         "vi": "(the topic title in Vietnamese)",
                     *         "en": "Articles: a, an, the"
                     *       },
                     *       "origin": "ai_checked",
                     *       "examples": [
                     *         {
                     *           "sentence": "My sister bought a bicycle, and the bicycle is green.",
                     *           "translation_vi": "(a Vietnamese translation of the sentence)",
                     *           "from_your_work": false
                     *         }
                     *       ],
                     *       "rule": {
                     *         "vi": "(the rule in Vietnamese)",
                     *         "en": "Use a or an the first time; use the when the listener knows which one."
                     *       },
                     *       "common_mistakes": [
                     *         {
                     *           "wrong": "I have cat.",
                     *           "right": "I have a cat.",
                     *           "note": {
                     *             "vi": "(the note in Vietnamese)",
                     *             "en": "A singular countable noun needs an article."
                     *           }
                     *         }
                     *       ],
                     *       "use_task": {
                     *         "vi": "(the task in Vietnamese)",
                     *         "en": "Write 2 sentences about things in your room."
                     *       },
                     *       "sources": [
                     *         {
                     *           "title": "English Grammar (Wikibooks)",
                     *           "url": "https://en.wikibooks.org/wiki/English_Grammar"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarLesson"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    startGrammarSession: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "topic_code": "GR-2-04",
                 *       "mode": "lesson"
                 *     }
                 */
                "application/json": components["schemas"]["StartGrammarSessionRequest"];
            };
        };
        responses: {
            /** @description The open session. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4001",
                     *       "topic_code": "GR-2-04",
                     *       "mode": "lesson",
                     *       "lesson_version": 1,
                     *       "step": "practice",
                     *       "state": "open",
                     *       "exercises": [
                     *         {
                     *           "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4002",
                     *           "kind": "choose_answer",
                     *           "instruction": {
                     *             "vi": "(the instruction in Vietnamese)",
                     *             "en": "Choose the right answer."
                     *           },
                     *           "text": "She is ___ engineer.",
                     *           "options": [
                     *             "a",
                     *             "an",
                     *             "the"
                     *           ],
                     *           "pieces": [],
                     *           "origin": "ai_checked"
                     *         }
                     *       ],
                     *       "answers": [],
                     *       "summary": null
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarSession"];
                };
            };
            /** @description A new session. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4001",
                     *       "topic_code": "GR-2-04",
                     *       "mode": "lesson",
                     *       "lesson_version": 1,
                     *       "step": "examples",
                     *       "state": "open",
                     *       "exercises": [
                     *         {
                     *           "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4002",
                     *           "kind": "choose_answer",
                     *           "instruction": {
                     *             "vi": "(the instruction in Vietnamese)",
                     *             "en": "Choose the right answer."
                     *           },
                     *           "text": "She is ___ engineer.",
                     *           "options": [
                     *             "a",
                     *             "an",
                     *             "the"
                     *           ],
                     *           "pieces": [],
                     *           "origin": "ai_checked"
                     *         }
                     *       ],
                     *       "answers": [],
                     *       "summary": null
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarSession"];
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
    getGrammarSession: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The grammar session. */
                session_id: components["parameters"]["GrammarSessionId"];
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
                     *       "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4001",
                     *       "topic_code": "GR-2-04",
                     *       "mode": "lesson",
                     *       "lesson_version": 1,
                     *       "step": "practice",
                     *       "state": "open",
                     *       "exercises": [
                     *         {
                     *           "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4002",
                     *           "kind": "choose_answer",
                     *           "instruction": {
                     *             "vi": "(the instruction in Vietnamese)",
                     *             "en": "Choose the right answer."
                     *           },
                     *           "text": "She is ___ engineer.",
                     *           "options": [
                     *             "a",
                     *             "an",
                     *             "the"
                     *           ],
                     *           "pieces": [],
                     *           "origin": "ai_checked"
                     *         }
                     *       ],
                     *       "answers": [],
                     *       "summary": null
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarSession"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    updateGrammarSession: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The grammar session. */
                session_id: components["parameters"]["GrammarSessionId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "step": "use"
                 *     }
                 */
                "application/json": components["schemas"]["UpdateGrammarSessionRequest"];
            };
        };
        responses: {
            /** @description The session. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4001",
                     *       "topic_code": "GR-2-04",
                     *       "mode": "lesson",
                     *       "lesson_version": 1,
                     *       "step": "use",
                     *       "state": "open",
                     *       "exercises": [
                     *         {
                     *           "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4002",
                     *           "kind": "choose_answer",
                     *           "instruction": {
                     *             "vi": "(the instruction in Vietnamese)",
                     *             "en": "Choose the right answer."
                     *           },
                     *           "text": "She is ___ engineer.",
                     *           "options": [
                     *             "a",
                     *             "an",
                     *             "the"
                     *           ],
                     *           "pieces": [],
                     *           "origin": "ai_checked"
                     *         }
                     *       ],
                     *       "answers": [],
                     *       "summary": null
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarSession"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes SESSION_FINISHED). */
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
    answerGrammarExercise: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The grammar session. */
                session_id: components["parameters"]["GrammarSessionId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4009",
                 *       "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4002",
                 *       "value": "an"
                 *     }
                 */
                "application/json": components["schemas"]["AnswerGrammarExerciseRequest"];
            };
        };
        responses: {
            /** @description Graded. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "answer_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4010",
                     *       "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4002",
                     *       "value": "an",
                     *       "correct": true,
                     *       "accepted": [
                     *         "an"
                     *       ],
                     *       "explanation": {
                     *         "vi": "(the explanation in Vietnamese)",
                     *         "en": "Use an before a vowel sound."
                     *       },
                     *       "error_code": "ART-01",
                     *       "feedback": null,
                     *       "disputed": false
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarAnswer"];
                };
            };
            /** @description Saved; the AI comment comes later. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "answer_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4011",
                     *       "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4002",
                     *       "value": "I adopted a cat last year.",
                     *       "correct": null,
                     *       "accepted": [],
                     *       "explanation": null,
                     *       "error_code": null,
                     *       "feedback": {
                     *         "state": "pending",
                     *         "needs_check": false,
                     *         "issues": [],
                     *         "ai": true
                     *       },
                     *       "disputed": false
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarAnswer"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes SESSION_FINISHED). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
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
    disputeGrammarFeedback: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The grammar answer. */
                answer_id: components["parameters"]["GrammarAnswerId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Marked as disputed. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes NO_FEEDBACK). */
            409: {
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
    withdrawGrammarDispute: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The grammar answer. */
                answer_id: components["parameters"]["GrammarAnswerId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The dispute is withdrawn. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    reportGrammarExercise: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The exercise. */
                exercise_id: components["parameters"]["ExerciseId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "reason": "two_correct_answers"
                 *     }
                 */
                "application/json": components["schemas"]["ReportGrammarExerciseRequest"];
            };
        };
        responses: {
            /** @description Report saved. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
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
    getGrammarPlacement: {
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
                     *       "state": "not_done",
                     *       "level": null,
                     *       "questions": [
                     *         {
                     *           "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4002",
                     *           "kind": "choose_answer",
                     *           "instruction": {
                     *             "vi": "(the instruction in Vietnamese)",
                     *             "en": "Choose the right answer."
                     *           },
                     *           "text": "She is ___ engineer.",
                     *           "options": [
                     *             "a",
                     *             "an",
                     *             "the"
                     *           ],
                     *           "pieces": [],
                     *           "origin": "ai_checked"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarPlacement"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    placeGrammarLevel: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "skip": true
                 *     }
                 */
                "application/json": components["schemas"]["PlaceGrammarLevelRequest"];
            };
        };
        responses: {
            /** @description The result. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "state": "done",
                     *       "level": 2
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarPlacementResult"];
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
    searchGrammar: {
        parameters: {
            query: {
                /** @description Keyword or error code. */
                q: string;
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
                     *           "topic_code": "GR-2-04",
                     *           "title": {
                     *             "vi": "(the topic title in Vietnamese)",
                     *             "en": "Articles: a, an, the"
                     *           },
                     *           "level": 2,
                     *           "available": true,
                     *           "matched": "keyword"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarSearchResult"];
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
    getDailySession: {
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
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "date": "2026-12-18",
                     *       "state": "planned",
                     *       "minutes_planned": 30,
                     *       "light": false,
                     *       "items": [
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4003",
                     *           "kind": "vocab_review",
                     *           "title": null,
                     *           "minutes": 5,
                     *           "reason": {
                     *             "code": "REVIEW_DUE",
                     *             "params": {
                     *               "count": 12
                     *             }
                     *           },
                     *           "state": "pending",
                     *           "position": null,
                     *           "target": {
                     *             "topic_code": null,
                     *             "section_id": null,
                     *             "pattern_id": null
                     *           }
                     *         },
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4004",
                     *           "kind": "grammar_lesson",
                     *           "title": {
                     *             "vi": "(the topic title in Vietnamese)",
                     *             "en": "Articles: a, an, the"
                     *           },
                     *           "minutes": 10,
                     *           "reason": {
                     *             "code": "REPEATED_ERROR",
                     *             "params": {
                     *               "count": 3,
                     *               "days": 7,
                     *               "error_code": "ART-01"
                     *             }
                     *           },
                     *           "state": "pending",
                     *           "position": null,
                     *           "target": {
                     *             "topic_code": "GR-2-04",
                     *             "section_id": null,
                     *             "pattern_id": null
                     *           }
                     *         }
                     *       ],
                     *       "minutes_this_week": 45,
                     *       "due_words": 12,
                     *       "exam_in_days": 64
                     *     }
                     */
                    "application/json": components["schemas"]["DailySession"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    updateDailySession: {
        parameters: {
            query?: never;
            header: {
                "If-Match": string;
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "ops": [
                 *         {
                 *           "op": "remove",
                 *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4003"
                 *         },
                 *         {
                 *           "op": "add",
                 *           "kind": "listening_exercise",
                 *           "minutes": 15
                 *         },
                 *         {
                 *           "op": "move",
                 *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4004",
                 *           "to_index": 0
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["UpdateDailySessionRequest"];
            };
        };
        responses: {
            /** @description The session. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "date": "2026-12-18",
                     *       "state": "planned",
                     *       "minutes_planned": 30,
                     *       "light": false,
                     *       "items": [
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4003",
                     *           "kind": "vocab_review",
                     *           "title": null,
                     *           "minutes": 5,
                     *           "reason": {
                     *             "code": "REVIEW_DUE",
                     *             "params": {
                     *               "count": 12
                     *             }
                     *           },
                     *           "state": "pending",
                     *           "position": null,
                     *           "target": {
                     *             "topic_code": null,
                     *             "section_id": null,
                     *             "pattern_id": null
                     *           }
                     *         },
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4004",
                     *           "kind": "grammar_lesson",
                     *           "title": {
                     *             "vi": "(the topic title in Vietnamese)",
                     *             "en": "Articles: a, an, the"
                     *           },
                     *           "minutes": 10,
                     *           "reason": {
                     *             "code": "REPEATED_ERROR",
                     *             "params": {
                     *               "count": 3,
                     *               "days": 7,
                     *               "error_code": "ART-01"
                     *             }
                     *           },
                     *           "state": "pending",
                     *           "position": null,
                     *           "target": {
                     *             "topic_code": "GR-2-04",
                     *             "section_id": null,
                     *             "pattern_id": null
                     *           }
                     *         }
                     *       ],
                     *       "minutes_this_week": 45,
                     *       "due_words": 12,
                     *       "exam_in_days": 64
                     *     }
                     */
                    "application/json": components["schemas"]["DailySession"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The session changed since the ETag. */
            412: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The session changed since the ETag.",
                     *       "status": 412,
                     *       "code": "PRECONDITION_FAILED",
                     *       "trace_id": "0af7651916cd43dd8448eb211c80319c"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    saveDailyItemProgress: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The item of today's session. */
                item_id: components["parameters"]["DailyItemId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "state": "paused",
                 *       "position": {
                 *         "step": "practice",
                 *         "index": 3
                 *       }
                 *     }
                 */
                "application/json": components["schemas"]["SaveDailyItemProgressRequest"];
            };
        };
        responses: {
            /** @description The session. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "date": "2026-12-18",
                     *       "state": "in_progress",
                     *       "minutes_planned": 30,
                     *       "light": false,
                     *       "items": [
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4003",
                     *           "kind": "vocab_review",
                     *           "title": null,
                     *           "minutes": 5,
                     *           "reason": {
                     *             "code": "REVIEW_DUE",
                     *             "params": {
                     *               "count": 12
                     *             }
                     *           },
                     *           "state": "pending",
                     *           "position": null,
                     *           "target": {
                     *             "topic_code": null,
                     *             "section_id": null,
                     *             "pattern_id": null
                     *           }
                     *         },
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4004",
                     *           "kind": "grammar_lesson",
                     *           "title": {
                     *             "vi": "(the topic title in Vietnamese)",
                     *             "en": "Articles: a, an, the"
                     *           },
                     *           "minutes": 10,
                     *           "reason": {
                     *             "code": "REPEATED_ERROR",
                     *             "params": {
                     *               "count": 3,
                     *               "days": 7,
                     *               "error_code": "ART-01"
                     *             }
                     *           },
                     *           "state": "pending",
                     *           "position": null,
                     *           "target": {
                     *             "topic_code": "GR-2-04",
                     *             "section_id": null,
                     *             "pattern_id": null
                     *           }
                     *         }
                     *       ],
                     *       "minutes_this_week": 45,
                     *       "due_words": 12,
                     *       "exam_in_days": 64
                     *     }
                     */
                    "application/json": components["schemas"]["DailySession"];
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
    rebuildDailySession: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "minutes": 20
                 *     }
                 */
                "application/json": components["schemas"]["RebuildDailySessionRequest"];
            };
        };
        responses: {
            /** @description The new session. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "date": "2026-12-18",
                     *       "state": "planned",
                     *       "minutes_planned": 20,
                     *       "light": false,
                     *       "items": [
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4003",
                     *           "kind": "vocab_review",
                     *           "title": null,
                     *           "minutes": 5,
                     *           "reason": {
                     *             "code": "REVIEW_DUE",
                     *             "params": {
                     *               "count": 12
                     *             }
                     *           },
                     *           "state": "pending",
                     *           "position": null,
                     *           "target": {
                     *             "topic_code": null,
                     *             "section_id": null,
                     *             "pattern_id": null
                     *           }
                     *         },
                     *         {
                     *           "item_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4004",
                     *           "kind": "grammar_lesson",
                     *           "title": {
                     *             "vi": "(the topic title in Vietnamese)",
                     *             "en": "Articles: a, an, the"
                     *           },
                     *           "minutes": 10,
                     *           "reason": {
                     *             "code": "REPEATED_ERROR",
                     *             "params": {
                     *               "count": 3,
                     *               "days": 7,
                     *               "error_code": "ART-01"
                     *             }
                     *           },
                     *           "state": "pending",
                     *           "position": null,
                     *           "target": {
                     *             "topic_code": "GR-2-04",
                     *             "section_id": null,
                     *             "pattern_id": null
                     *           }
                     *         }
                     *       ],
                     *       "minutes_this_week": 45,
                     *       "due_words": 12,
                     *       "exam_in_days": 64
                     *     }
                     */
                    "application/json": components["schemas"]["DailySession"];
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
    getStudyPlan: {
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
                     *       "sessions_per_week": 5,
                     *       "minutes": 30,
                     *       "target_date": "2027-03-20",
                     *       "source": "suggested",
                     *       "reasons": [
                     *         {
                     *           "code": "GAP_TO_TARGET",
                     *           "params": {
                     *             "skill": "listening"
                     *           }
                     *         }
                     *       ],
                     *       "warnings": []
                     *     }
                     */
                    "application/json": components["schemas"]["StudyPlan"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    saveStudyPlan: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "sessions_per_week": 5,
                 *       "minutes": 30
                 *     }
                 */
                "application/json": components["schemas"]["SaveStudyPlanRequest"];
            };
        };
        responses: {
            /** @description The plan. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "sessions_per_week": 5,
                     *       "minutes": 30,
                     *       "target_date": "2027-03-20",
                     *       "source": "user",
                     *       "reasons": [],
                     *       "warnings": []
                     *     }
                     */
                    "application/json": components["schemas"]["StudyPlan"];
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
    startGuidedSession: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "skill": "listening"
                 *     }
                 */
                "application/json": components["schemas"]["StartGuidedSessionRequest"];
            };
        };
        responses: {
            /** @description The open session. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4005",
                     *       "state": "open",
                     *       "step": "keywords",
                     *       "position_ms": 0,
                     *       "steps": [
                     *         {
                     *           "step": "keywords",
                     *           "minutes": 3
                     *         },
                     *         {
                     *           "step": "listen",
                     *           "minutes": 4
                     *         },
                     *         {
                     *           "step": "diagnose",
                     *           "minutes": 6
                     *         },
                     *         {
                     *           "step": "fix",
                     *           "minutes": 5
                     *         },
                     *         {
                     *           "step": "wrap_up",
                     *           "minutes": 2
                     *         }
                     *       ],
                     *       "test_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4006",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4007",
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4008",
                     *       "part": 1,
                     *       "attempt_id": null,
                     *       "keywords": [
                     *         {
                     *           "headword": "deposit",
                     *           "meaning": {
                     *             "vi": "(the meaning in Vietnamese)",
                     *             "en": "money paid in advance"
                     *           },
                     *           "card_id": null
                     *         }
                     *       ],
                     *       "previous": {
                     *         "correct": 6,
                     *         "total": 10
                     *       },
                     *       "result": null,
                     *       "reason": {
                     *         "code": "WEAK_SKILL",
                     *         "params": {
                     *           "skill": "listening"
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["GuidedSession"];
                };
            };
            /** @description A new session. */
            201: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4005",
                     *       "state": "open",
                     *       "step": "keywords",
                     *       "position_ms": 0,
                     *       "steps": [
                     *         {
                     *           "step": "keywords",
                     *           "minutes": 3
                     *         },
                     *         {
                     *           "step": "listen",
                     *           "minutes": 4
                     *         },
                     *         {
                     *           "step": "diagnose",
                     *           "minutes": 6
                     *         },
                     *         {
                     *           "step": "fix",
                     *           "minutes": 5
                     *         },
                     *         {
                     *           "step": "wrap_up",
                     *           "minutes": 2
                     *         }
                     *       ],
                     *       "test_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4006",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4007",
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4008",
                     *       "part": 1,
                     *       "attempt_id": null,
                     *       "keywords": [
                     *         {
                     *           "headword": "deposit",
                     *           "meaning": {
                     *             "vi": "(the meaning in Vietnamese)",
                     *             "en": "money paid in advance"
                     *           },
                     *           "card_id": null
                     *         }
                     *       ],
                     *       "previous": {
                     *         "correct": 6,
                     *         "total": 10
                     *       },
                     *       "result": null,
                     *       "reason": {
                     *         "code": "WEAK_SKILL",
                     *         "params": {
                     *           "skill": "listening"
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["GuidedSession"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description No lesson to use yet (code NO_CONTENT). */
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
    getGuidedSession: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The listening session. */
                session_id: components["parameters"]["GuidedSessionId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4005",
                     *       "state": "open",
                     *       "step": "keywords",
                     *       "position_ms": 0,
                     *       "steps": [
                     *         {
                     *           "step": "keywords",
                     *           "minutes": 3
                     *         },
                     *         {
                     *           "step": "listen",
                     *           "minutes": 4
                     *         },
                     *         {
                     *           "step": "diagnose",
                     *           "minutes": 6
                     *         },
                     *         {
                     *           "step": "fix",
                     *           "minutes": 5
                     *         },
                     *         {
                     *           "step": "wrap_up",
                     *           "minutes": 2
                     *         }
                     *       ],
                     *       "test_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4006",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4007",
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4008",
                     *       "part": 1,
                     *       "attempt_id": null,
                     *       "keywords": [
                     *         {
                     *           "headword": "deposit",
                     *           "meaning": {
                     *             "vi": "(the meaning in Vietnamese)",
                     *             "en": "money paid in advance"
                     *           },
                     *           "card_id": null
                     *         }
                     *       ],
                     *       "previous": {
                     *         "correct": 6,
                     *         "total": 10
                     *       },
                     *       "result": null,
                     *       "reason": {
                     *         "code": "WEAK_SKILL",
                     *         "params": {
                     *           "skill": "listening"
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["GuidedSession"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS). */
            409: {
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
    updateGuidedSession: {
        parameters: {
            query?: never;
            header: {
                "If-Match": string;
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The listening session. */
                session_id: components["parameters"]["GuidedSessionId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "step": "listen",
                 *       "position_ms": 0
                 *     }
                 */
                "application/json": components["schemas"]["UpdateGuidedSessionRequest"];
            };
        };
        responses: {
            /** @description The session. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "session_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4005",
                     *       "state": "open",
                     *       "step": "listen",
                     *       "position_ms": 0,
                     *       "steps": [
                     *         {
                     *           "step": "keywords",
                     *           "minutes": 3
                     *         },
                     *         {
                     *           "step": "listen",
                     *           "minutes": 4
                     *         },
                     *         {
                     *           "step": "diagnose",
                     *           "minutes": 6
                     *         },
                     *         {
                     *           "step": "fix",
                     *           "minutes": 5
                     *         },
                     *         {
                     *           "step": "wrap_up",
                     *           "minutes": 2
                     *         }
                     *       ],
                     *       "test_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4006",
                     *       "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4007",
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d4008",
                     *       "part": 1,
                     *       "attempt_id": null,
                     *       "keywords": [
                     *         {
                     *           "headword": "deposit",
                     *           "meaning": {
                     *             "vi": "(the meaning in Vietnamese)",
                     *             "en": "money paid in advance"
                     *           },
                     *           "card_id": null
                     *         }
                     *       ],
                     *       "previous": {
                     *         "correct": 6,
                     *         "total": 10
                     *       },
                     *       "result": null,
                     *       "reason": {
                     *         "code": "WEAK_SKILL",
                     *         "params": {
                     *           "skill": "listening"
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["GuidedSession"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The session changed since the ETag. */
            412: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The session changed since the ETag.",
                     *       "status": 412,
                     *       "code": "PRECONDITION_FAILED",
                     *       "trace_id": "0af7651916cd43dd8448eb211c80319c"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getProgressOverview: {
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
                     *       "bands": [
                     *         {
                     *           "skill": "listening",
                     *           "available": true,
                     *           "band": {
                     *             "low": 5,
                     *             "high": 6
                     *           },
                     *           "basis": "provisional",
                     *           "valid_exams": 1,
                     *           "need_more": 1
                     *         },
                     *         {
                     *           "skill": "reading",
                     *           "available": false,
                     *           "band": null,
                     *           "basis": "none",
                     *           "valid_exams": 0,
                     *           "need_more": 2
                     *         },
                     *         {
                     *           "skill": "writing",
                     *           "available": false,
                     *           "band": null,
                     *           "basis": "none",
                     *           "valid_exams": 0,
                     *           "need_more": 2
                     *         },
                     *         {
                     *           "skill": "speaking",
                     *           "available": false,
                     *           "band": null,
                     *           "basis": "none",
                     *           "valid_exams": 0,
                     *           "need_more": 2
                     *         }
                     *       ],
                     *       "overall": null,
                     *       "overall_reason": "NEEDS_FOUR_SKILLS",
                     *       "target_band": 6.5,
                     *       "exam_in_days": 86,
                     *       "week": {
                     *         "minutes": 64,
                     *         "goal_minutes": 150,
                     *         "days": [
                     *           {
                     *             "date": "2026-12-21",
                     *             "minutes": 30
                     *           },
                     *           {
                     *             "date": "2026-12-22",
                     *             "minutes": 22
                     *           },
                     *           {
                     *             "date": "2026-12-23",
                     *             "minutes": 0
                     *           },
                     *           {
                     *             "date": "2026-12-24",
                     *             "minutes": 12
                     *           },
                     *           {
                     *             "date": "2026-12-25",
                     *             "minutes": 0
                     *           },
                     *           {
                     *             "date": "2026-12-26",
                     *             "minutes": 0
                     *           },
                     *           {
                     *             "date": "2026-12-27",
                     *             "minutes": 0
                     *           }
                     *         ]
                     *       },
                     *       "month": [
                     *         {
                     *           "date": "2026-12-21",
                     *           "minutes": 30,
                     *           "goal_met": true
                     *         }
                     *       ],
                     *       "next_action": {
                     *         "kind": "vocab_review",
                     *         "reason": {
                     *           "code": "REVIEW_DUE",
                     *           "params": {
                     *             "count": 18
                     *           }
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["ProgressOverview"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getSkillProgress: {
        parameters: {
            query?: {
                /** @description Time span. Absent means `90d`. */
                range?: "30d" | "90d" | "all";
            };
            header?: never;
            path: {
                /** @description The skill. */
                skill: components["schemas"]["Skill"];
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
                     *       "skill": "listening",
                     *       "available": true,
                     *       "points": [
                     *         {
                     *           "at": "2026-12-24T08:30:00Z",
                     *           "attempt_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5001",
                     *           "low": 5,
                     *           "high": 6,
                     *           "counted": true,
                     *           "excluded": null
                     *         }
                     *       ],
                     *       "ai_points": [],
                     *       "markers": [],
                     *       "by_question_type": [
                     *         {
                     *           "question_type": "form_completion",
                     *           "answered": 10,
                     *           "correct": 7
                     *         }
                     *       ],
                     *       "by_topic": [
                     *         {
                     *           "topic": "travel",
                     *           "answered": 10,
                     *           "correct": 7
                     *         }
                     *       ],
                     *       "level": {
                     *         "current": 2,
                     *         "missing": []
                     *       },
                     *       "median_seconds_per_question": 41.5,
                     *       "compare": null
                     *     }
                     */
                    "application/json": components["schemas"]["SkillProgress"];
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
    getGrammarProgress: {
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
                     *       "levels": [
                     *         {
                     *           "level": 1,
                     *           "not_started": 14,
                     *           "learning": 1,
                     *           "good_at_exercises": 0,
                     *           "usable": 0
                     *         },
                     *         {
                     *           "level": 2,
                     *           "not_started": 14,
                     *           "learning": 1,
                     *           "good_at_exercises": 0,
                     *           "usable": 0
                     *         },
                     *         {
                     *           "level": 3,
                     *           "not_started": 14,
                     *           "learning": 1,
                     *           "good_at_exercises": 0,
                     *           "usable": 0
                     *         },
                     *         {
                     *           "level": 4,
                     *           "not_started": 14,
                     *           "learning": 1,
                     *           "good_at_exercises": 0,
                     *           "usable": 0
                     *         }
                     *       ],
                     *       "topics": [
                     *         {
                     *           "topic_code": "GR-1-01",
                     *           "title": {
                     *             "vi": null,
                     *             "en": "Present simple"
                     *           },
                     *           "mastery": "learning",
                     *           "next_review_at": "2026-12-24T08:30:00Z"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["GrammarProgress"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listReports: {
        parameters: {
            query?: {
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
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5001",
                     *           "kind": "weekly",
                     *           "period_start": "2026-12-14",
                     *           "period_end": "2026-12-20",
                     *           "created_at": "2026-12-21T01:00:00Z"
                     *         }
                     *       ],
                     *       "next_cursor": null
                     *     }
                     */
                    "application/json": {
                        items: components["schemas"]["ReportSummary"][];
                        next_cursor: string | null;
                    };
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
    getReport: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The report. */
                report_id: string;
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
                     *       "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5001",
                     *       "kind": "weekly",
                     *       "period_start": "2026-12-14",
                     *       "period_end": "2026-12-20",
                     *       "created_at": "2026-12-21T01:00:00Z",
                     *       "minutes": 124,
                     *       "days_studied": 5,
                     *       "band_changes": [
                     *         {
                     *           "skill": "listening",
                     *           "from": null,
                     *           "to": {
                     *             "low": 5,
                     *             "high": 6
                     *           }
                     *         }
                     *       ],
                     *       "top_errors": [
                     *         {
                     *           "pattern_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5002",
                     *           "code": "ART-01",
                     *           "count": 4
                     *         }
                     *       ],
                     *       "improvement": null,
                     *       "next_action": {
                     *         "code": "REVIEW_DUE",
                     *         "params": {
                     *           "count": 18
                     *         }
                     *       },
                     *       "weeks": [],
                     *       "gap_to_target": 1,
                     *       "comment": null
                     *     }
                     */
                    "application/json": components["schemas"]["Report"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    exportProgress: {
        parameters: {
            query: {
                /** @description File format. */
                format: "csv" | "pdf";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The file, in the requested format. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example date,minutes
                     *     2026-12-21,30
                     */
                    "text/csv": string;
                    /** @example %PDF-1.7 */
                    "application/pdf": string;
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
    exportErrors: {
        parameters: {
            query: {
                /** @description File format. */
                format: "csv" | "pdf";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The file, in the requested format. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example date,skill,code,cause,count
                     *     2026-12-21,listening,FORM_COMPLETION,SPELLING,2
                     */
                    "text/csv": string;
                    /** @example %PDF-1.7 */
                    "application/pdf": string;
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
    getStreak: {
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
                     *       "current": 6,
                     *       "longest": 21,
                     *       "today": {
                     *         "minutes": 3,
                     *         "counted": false,
                     *         "goal_minutes": 30,
                     *         "goal_met": false
                     *       },
                     *       "protects_left": 1,
                     *       "makeup": null,
                     *       "days": [
                     *         {
                     *           "date": "2026-12-22",
                     *           "state": "studied"
                     *         },
                     *         {
                     *           "date": "2026-12-23",
                     *           "state": "protected"
                     *         },
                     *         {
                     *           "date": "2026-12-24",
                     *           "state": "today"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Streak"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getRewards: {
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
                     *       "enabled": true,
                     *       "points_total": 340,
                     *       "points_today": 20,
                     *       "daily_cap": 100,
                     *       "badges": [
                     *         {
                     *           "code": "STREAK_7",
                     *           "earned_at": "2026-12-24T08:30:00Z"
                     *         },
                     *         {
                     *           "code": "STREAK_30",
                     *           "earned_at": null
                     *         }
                     *       ],
                     *       "challenge": {
                     *         "code": "DICTATION_3",
                     *         "done": 1,
                     *         "target": 3,
                     *         "week_start": "2026-12-21",
                     *         "options": [
                     *           "DICTATION_3",
                     *           "REVIEW_5"
                     *         ]
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["Rewards"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    updateRewards: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "enabled": false
                 *     }
                 */
                "application/json": {
                    enabled: boolean;
                };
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
                     *       "enabled": false,
                     *       "points_total": 340,
                     *       "points_today": 20,
                     *       "daily_cap": 100,
                     *       "badges": [
                     *         {
                     *           "code": "STREAK_7",
                     *           "earned_at": "2026-12-24T08:30:00Z"
                     *         },
                     *         {
                     *           "code": "STREAK_30",
                     *           "earned_at": null
                     *         }
                     *       ],
                     *       "challenge": {
                     *         "code": "DICTATION_3",
                     *         "done": 1,
                     *         "target": 3,
                     *         "week_start": "2026-12-21",
                     *         "options": [
                     *           "DICTATION_3",
                     *           "REVIEW_5"
                     *         ]
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["Rewards"];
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
    chooseWeeklyChallenge: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "code": "DICTATION_3"
                 *     }
                 */
                "application/json": {
                    code: string;
                };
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
                     *       "enabled": true,
                     *       "points_total": 340,
                     *       "points_today": 20,
                     *       "daily_cap": 100,
                     *       "badges": [
                     *         {
                     *           "code": "STREAK_7",
                     *           "earned_at": "2026-12-24T08:30:00Z"
                     *         },
                     *         {
                     *           "code": "STREAK_30",
                     *           "earned_at": null
                     *         }
                     *       ],
                     *       "challenge": {
                     *         "code": "DICTATION_3",
                     *         "done": 1,
                     *         "target": 3,
                     *         "week_start": "2026-12-21",
                     *         "options": [
                     *           "DICTATION_3",
                     *           "REVIEW_5"
                     *         ]
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["Rewards"];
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
    compensateStreak: {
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
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "date": "2026-12-23",
                 *       "reason": "Service outage in the evening"
                 *     }
                 */
                "application/json": {
                    /** Format: date */
                    date: string;
                    reason: string;
                    user_ids?: string[];
                };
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
                     *       "affected": 12
                     *     }
                     */
                    "application/json": {
                        affected: number;
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["StepUpForbidden"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listNotifications: {
        parameters: {
            query?: {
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
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5001",
                     *           "group": "study",
                     *           "kind": "REVIEW_DUE",
                     *           "params": {
                     *             "count": 18,
                     *             "minutes": 8
                     *           },
                     *           "target": {
                     *             "screen": "vocab_review",
                     *             "id": null
                     *           },
                     *           "created_at": "2026-12-24T08:30:00Z",
                     *           "read_at": null
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "unread": 1
                     *     }
                     */
                    "application/json": {
                        items: components["schemas"]["Notification"][];
                        next_cursor: string | null;
                        unread: number;
                    };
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
    markNotificationsRead: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "ids": [
                 *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5001"
                 *       ]
                 *     }
                 */
                "application/json": {
                    ids: string[];
                } | {
                    /** Format: date-time */
                    before: string;
                };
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
                     *       "unread": 0
                     *     }
                     */
                    "application/json": {
                        unread: number;
                    };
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
    snoozeNotification: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description The notification. */
                notification_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Reminds again in 30 minutes, inside the daily limit. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getNotificationSettings: {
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
                     *       "groups": [
                     *         {
                     *           "group": "study",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "result",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "content",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "account",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         }
                     *       ],
                     *       "quiet_start": "22:00",
                     *       "quiet_end": "07:00",
                     *       "report_email": false,
                     *       "suggested_reminder_time": "21:00",
                     *       "channel_order": [
                     *         "push",
                     *         "telegram",
                     *         "calendar",
                     *         "inbox"
                     *       ],
                     *       "push": {
                     *         "public_key": null,
                     *         "subscriptions": 0
                     *       },
                     *       "telegram": {
                     *         "linked": false
                     *       },
                     *       "calendar": {
                     *         "active": false
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["NotificationSettings"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    saveNotificationSettings: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "quiet_start": "23:00",
                 *       "report_email": true
                 *     }
                 */
                "application/json": components["schemas"]["NotificationSettingsInput"];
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
                     *       "groups": [
                     *         {
                     *           "group": "study",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "result",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "content",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "account",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         }
                     *       ],
                     *       "quiet_start": "22:00",
                     *       "quiet_end": "07:00",
                     *       "report_email": false,
                     *       "suggested_reminder_time": "21:00",
                     *       "channel_order": [
                     *         "push",
                     *         "telegram",
                     *         "calendar",
                     *         "inbox"
                     *       ],
                     *       "push": {
                     *         "public_key": null,
                     *         "subscriptions": 0
                     *       },
                     *       "telegram": {
                     *         "linked": false
                     *       },
                     *       "calendar": {
                     *         "active": false
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["NotificationSettings"];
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
    addPushSubscription: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "endpoint": "https://push.example.test/send/abc123",
                 *       "p256dh": "BNcRdreALRFXTkOOUHK1EtK2wtaz5Ry4YfYCA_0QTpQtUbVlUls0VJXg7A8u-Ts1XbjhazAkj7I99e8QcYP7DkM",
                 *       "auth": "tBHItJI5svbpez7KI4CCXg",
                 *       "device_label": "Laptop"
                 *     }
                 */
                "application/json": {
                    /** Format: uri */
                    endpoint: string;
                    p256dh: string;
                    auth: string;
                    device_label?: string;
                };
            };
        };
        responses: {
            /** @description Saved. The same endpoint replaces the old subscription. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    removePushSubscription: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "endpoint": "https://push.example.test/send/abc123"
                 *     }
                 */
                "application/json": {
                    /** Format: uri */
                    endpoint: string;
                };
            };
        };
        responses: {
            /** @description Removed. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    setChannelOrder: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "channels": [
                 *         "push",
                 *         "telegram",
                 *         "calendar",
                 *         "inbox"
                 *       ]
                 *     }
                 */
                "application/json": {
                    channels: components["schemas"]["Channel"][];
                };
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
                     *       "groups": [
                     *         {
                     *           "group": "study",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "result",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "content",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         },
                     *         {
                     *           "group": "account",
                     *           "channels": {
                     *             "inbox": true,
                     *             "push": true,
                     *             "telegram": true,
                     *             "calendar": true
                     *           }
                     *         }
                     *       ],
                     *       "quiet_start": "22:00",
                     *       "quiet_end": "07:00",
                     *       "report_email": false,
                     *       "suggested_reminder_time": "21:00",
                     *       "channel_order": [
                     *         "push",
                     *         "telegram",
                     *         "calendar",
                     *         "inbox"
                     *       ],
                     *       "push": {
                     *         "public_key": null,
                     *         "subscriptions": 0
                     *       },
                     *       "telegram": {
                     *         "linked": false
                     *       },
                     *       "calendar": {
                     *         "active": false
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["NotificationSettings"];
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
    testNotification: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "channel": "push"
                 *     }
                 */
                "application/json": {
                    channel: components["schemas"]["Channel"];
                };
            };
        };
        responses: {
            /** @description The message is on its way. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "channel": "push"
                     *     }
                     */
                    "application/json": {
                        channel: components["schemas"]["Channel"];
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The channel is not set up (codes CHANNEL_NOT_CONNECTED). */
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
    createTelegramLink: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The link to open. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "deep_link": "https://t.me/example_bot?start=abc123",
                     *       "expires_at": "2026-12-24T08:30:00Z"
                     *     }
                     */
                    "application/json": {
                        /** Format: uri */
                        deep_link: string;
                        /** Format: date-time */
                        expires_at: string;
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    removeTelegramLink: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Disconnected. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    createCalendarFeed: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The new link. The old one stops working. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "url": "https://learn.example.test/calendar/abc123.ics"
                     *     }
                     */
                    "application/json": {
                        /** Format: uri */
                        url: string;
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    removeCalendarFeed: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Removed. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getSyncChanges: {
        parameters: {
            query?: {
                /** @description Opaque `next` of the last call, or `cursor` of the pack. Absent: from the start. */
                since?: string;
                /** @description Most changes to return. */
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
                     *       "changes": [
                     *         {
                     *           "kind": "card_deleted",
                     *           "card_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5004"
                     *         }
                     *       ],
                     *       "next": "c2VxOjQz",
                     *       "has_more": false
                     *     }
                     */
                    "application/json": {
                        changes: components["schemas"]["SyncChange"][];
                        next: string;
                        has_more: boolean;
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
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
    pushSyncChanges: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "ops": [
                 *         {
                 *           "op": "card_create",
                 *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5001",
                 *           "at": "2026-12-24T08:30:00Z",
                 *           "card_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5005",
                 *           "card": {
                 *             "headword": "itinerary"
                 *           }
                 *         },
                 *         {
                 *           "op": "grammar_answer",
                 *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5002",
                 *           "at": "2026-12-24T08:30:00Z",
                 *           "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5006",
                 *           "value": "walks"
                 *         },
                 *         {
                 *           "op": "card_delete",
                 *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5003",
                 *           "at": "2026-12-24T08:30:00Z",
                 *           "card_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5004",
                 *           "base_revision": 2
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": {
                    sent_at?: components["schemas"]["SentAt"];
                    ops: components["schemas"]["SyncOp"][];
                };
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
                     *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5001",
                     *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5002",
                     *         "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5003"
                     *       ],
                     *       "duplicates": [],
                     *       "conflicts": [],
                     *       "rejected": [],
                     *       "merged": [
                     *         {
                     *           "op_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5001",
                     *           "card_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5005",
                     *           "merged_into": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5007"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SyncResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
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
    getSyncPack: {
        parameters: {
            query?: never;
            header?: {
                "If-None-Match"?: string;
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Success. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "generated_at": "2026-12-24T08:30:00Z",
                     *       "cursor": "c2VxOjQy",
                     *       "cards": [],
                     *       "grammar": [
                     *         {
                     *           "topic_code": "GR-1-01",
                     *           "lesson": {
                     *             "topic_code": "GR-1-01",
                     *             "version": 1,
                     *             "level": 1,
                     *             "title": {
                     *               "vi": null,
                     *               "en": "Present simple"
                     *             },
                     *             "origin": "ai_checked",
                     *             "examples": [
                     *               {
                     *                 "sentence": "The museum opens at nine.",
                     *                 "translation_vi": null,
                     *                 "from_your_work": false
                     *               }
                     *             ],
                     *             "rule": {
                     *               "vi": null,
                     *               "en": "Add -s to the verb after he, she and it."
                     *             },
                     *             "common_mistakes": [],
                     *             "use_task": {
                     *               "vi": null,
                     *               "en": "Write one sentence about your morning."
                     *             },
                     *             "sources": []
                     *           },
                     *           "exercises": [
                     *             {
                     *               "exercise_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d5002",
                     *               "kind": "fill_blank",
                     *               "instruction": {
                     *                 "vi": null,
                     *                 "en": "Fill the gap."
                     *               },
                     *               "text": "She ___ (walk) to work.",
                     *               "options": [],
                     *               "pieces": [],
                     *               "origin": "ai_checked",
                     *               "accepted": [
                     *                 "walks"
                     *               ],
                     *               "explanation": {
                     *                 "vi": null,
                     *                 "en": "Third person singular takes -s."
                     *               }
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "errors": []
                     *     }
                     */
                    "application/json": components["schemas"]["SyncPack"];
                };
            };
            /** @description The pack did not change. */
            304: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The request cannot be done now (codes EXAM_IN_PROGRESS). */
            409: {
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
    listLearningAudit: {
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
