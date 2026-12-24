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
        get: operations["contentHealth"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/uploads": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ask to upload a file in parts.
         * @description Returns one pre-signed address per part. The same file (same sha256) asked again returns the open upload. Duplicate files are not reported here; the duplicate check runs at import and only inside the caller's own files.
         */
        post: operations["createUpload"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/uploads/{upload_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Which parts are already uploaded (resume an upload).
         * @description Part numbers in `parts_done` do not need to be sent again. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getUpload"];
        put?: never;
        post?: never;
        /**
         * Cancel an upload.
         * @description An upload already used by an import answers 409 IN_USE. A record that is not the caller's answers 404, never 403.
         */
        delete: operations["cancelUpload"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/uploads/{upload_id}/complete": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Join the parts, check the real file type and scan for viruses.
         * @description If a part is missing the answer is 409 PARTS_MISSING and `errors[]` lists the missing part numbers; this is how an interrupted upload is told to continue. A record that is not the caller's answers 404, never 403.
         */
        post: operations["completeUpload"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * My import drafts.
         * @description Newest first.
         */
        get: operations["listImports"];
        put?: never;
        /**
         * Start an import from uploaded files.
         * @description The import runs in the background; read progress with `getImport`. The duplicate check only looks inside the caller's own files: a duplicate answers 409 DUPLICATE_IMPORT with `existing_import_id`, the older draft to open. Kind `speaking_set` is built in slice 10 and answers 422 with `errors[]` `{field: kind, code: NOT_AVAILABLE}` until then. A `file_id` that is not the caller's answers 404, never 403; the whole call fails and nothing is created. `youtube_url` and `youtube_part` embed a video as the audio of one Listening part; `file_ids` still needs at least one file because the question pages come from files.
         */
        post: operations["createImport"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * State of every step of an import.
         * @description The `ETag` changes when the state changes. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getImport"];
        put?: never;
        post?: never;
        /**
         * Drop an import draft.
         * @description A record that is not the caller's answers 404, never 403.
         */
        delete: operations["deleteImport"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}/detected-tests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The tests found in a book.
         * @description Answers 409 NOT_READY until the step has finished. A record that is not the caller's answers 404, never 403.
         */
        get: operations["listDetectedTests"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}/select-tests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Choose the tests to import.
         * @description Between 1 and 4 tests. A record that is not the caller's answers 404, never 403.
         */
        post: operations["selectTests"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}/audio-map": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Which audio file is which test and part.
         * @description One item per audio file of the import, in upload order. While nothing is confirmed (`confirmed: false`) a file named `t1_audio1` ... `t1_audio4` (also with `-` or a space, any case, any extension) is suggested as Test 1 Part 1..4 with `origin: suggested`; a name that is not clear, or that two files share, gets `origin: none`. Suggestions are computed on each call and never stored, and the import only follows the confirmed map: confirm with `setAudioMap`, take the confirmation back with `setAudioMap` and an empty `items`. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getAudioMap"];
        /**
         * Confirm which audio file is which test and part.
         * @description A part given twice answers 422 PART_DUPLICATED. A record that is not the caller's answers 404, never 403.
         */
        put: operations["setAudioMap"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}/pages/{n}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * A page image of the imported file.
         * @description The link expires; ask again when it does. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getImportPage"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}/sections/{skill}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The split section to preview.
         * @description The preview belongs to the owner of the draft only, so answers are allowed here. Every mark counts on the source timeline; to play it use the part's `playback` plan. Answers 409 NOT_READY until the section is ready. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getImportSection"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Edit a section with a list of operations.
         * @description Needs `If-Match` with the `ETag` of the last read; a stale value answers 412 PRECONDITION_FAILED. Marks must satisfy 0 <= start_ms < end_ms <= source_duration_ms of the part, else 422 with `errors[]` code MARK_OUT_OF_RANGE or MARK_ORDER; an `insert_silence` with `at_ms` past `source_duration_ms` answers MARK_OUT_OF_RANGE too. A cut or silence needs a part with an audio file (NO_AUDIO), a silence of 1 to 600000 ms (OUT_OF_RANGE on `duration_ms`) and at most 200 silences per part (TOO_MANY_EDITS). Cuts and silences only change the playback plan; they never move a stored mark. `dismiss_hint` hides a suggestion of `warnings` (NO_HINT when the part has none); undo shows it again. A record that is not the caller's answers 404, never 403.
         */
        patch: operations["editImportSection"];
        trace?: never;
    };
    "/api/v1/imports/{import_id}/sections/{skill}/undo": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Undo the last edit of a section.
         * @description Answers 409 NOTHING_TO_UNDO when there is no edit left. A record that is not the caller's answers 404, never 403.
         */
        post: operations["undoImportSection"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}/retry": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Run again from a failed step.
         * @description A step that did not fail answers 409 STEP_NOT_FAILED. A record that is not the caller's answers 404, never 403.
         */
        post: operations["retryImport"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}/files/{slot}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Replace one bad file of an import.
         * @description For a slot that has an `open` entry in `problems`. The new file must be the caller's, clean, and of the same
         *     family as the old one (PDF, photo or Word versus audio). Only the steps that read this file run again: a new
         *     audio file does not run page splitting or reading of pages again, and a new PDF does not run speech-to-text
         *     again. A slot whose second file is bad again is rejected: the file is left out, the good parts stay in the draft
         *     and the import can still be completed after the person confirms the warning. Needs `Idempotency-Key`. A record
         *     that is not the caller's, an unknown slot or an unknown file answers 404, never 403.
         */
        put: operations["putImportFile"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/imports/{import_id}/originals": {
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
         * Move a page kept as an original to another skill.
         * @description Whole-exam files keep the pages of Reading, Writing and Speaking as originals. When the AI put a page under the
         *     wrong skill, move it here before Complete. `page` is the page number of `GET /api/v1/imports/{import_id}/pages/{n}`;
         *     `none` leaves the page out. Only while the import is a draft (else 409 `NOT_A_DRAFT`) and only for pages that are
         *     not Listening pages (422 `PAGE_IS_LISTENING`, field `moves[i].page`). Nothing runs again. Needs `Idempotency-Key`.
         *     A record that is not the caller's answers 404, never 403.
         */
        patch: operations["moveImportOriginals"];
        trace?: never;
    };
    "/api/v1/imports/{import_id}/complete": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Finish the import and make the tests.
         * @description Visibility `contribute` offers the finished test for review and opens one item in the review queue. It answers 422
         *     `COPYRIGHT_BLOCKED`, leaving the draft a draft, when the test comes from a book, is marked official, or a publisher
         *     name is in its title, the title of its book or a file name (F01-R19). A record that is not the caller's answers
         *     404, never 403.
         */
        post: operations["completeImport"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/test-sets": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Test sets I can see.
         * @description Newest first.
         */
        get: operations["listTestSets"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/test-sets/{test_set_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * One test set with its tests.
         * @description A record that is not the caller's answers 404, never 403.
         */
        get: operations["getTestSet"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/tests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Search and filter the library.
         * @description Every filter works alone and combined. `topic` and `question_type` are codes of the fixed lists of the product (topics, question types); a code
         *     that is not on the list answers 422 `INVALID`. They match the label that is shown: the person's own label, else
         *     the AI's. `source=official` never returns a test written by AI (`ai_made`). `done=true` keeps tests of which
         *     the caller finished a section (of `skill` when it is given), `done=false` the others.
         */
        get: operations["listTests"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/tests/{test_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * One test: sections, labels and whether it can be taken as an exam.
         * @description A withdrawn test answers 410 WITHDRAWN. A record that is not the caller's answers 404, never 403.
         */
        get: operations["getTest"];
        put?: never;
        post?: never;
        /**
         * Put a test in the trash.
         * @description The test leaves every list and keeps its labels and sections. It can be restored for 30 days
         *     (`restoreTest`), then it is deleted for good. Practice scores are kept. A second call, a test that is not the
         *     caller's and an unknown id answer 404.
         */
        delete: operations["deleteTest"];
        options?: never;
        head?: never;
        /**
         * Rename a test and set its labels by hand.
         * @description F01-R23. Every member is optional; an unknown member answers 422 `UNKNOWN_FIELD`. A label set here is the
         *     person's own and no AI ever overwrites it: `null` clears it and the AI's label (if any) shows again. A code
         *     that is not on the list answers 422 `INVALID` with the field path; a part or group the test does not have
         *     answers 422 `UNKNOWN_TARGET`. Question types are accepted for the groups of a Listening section only for now.
         *     `visibility` offers the test for review (`contribute`) or takes it back (`private`, which cancels the open review
         *     items and ends sharing). A publisher name or a book source answers 422 `COPYRIGHT_BLOCKED` when the test is or
         *     becomes `contribute`. A test that is not the caller's, a trashed one or a draft answers 404; a withdrawn one 410.
         */
        patch: operations["updateTest"];
        trace?: never;
    };
    "/api/v1/trash/tests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * My tests in the trash.
         * @description Newest deleted first. A test stays here for 30 days.
         */
        get: operations["listTrashedTests"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/trash/tests/{test_id}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Take a test out of the trash.
         * @description Within 30 days of the deletion. The test comes back with its labels and sections unchanged. A test that is
         *     unknown, not the caller's, not in the trash or older than 30 days answers 404. When the number of the test in
         *     its book was taken meanwhile it answers 409 `NUMBER_TAKEN` and stays in the trash.
         *     A test withdrawn meanwhile leaves the trash and answers 200; it stays hidden, `GET` answers 410, until it is
         *     reinstated.
         */
        post: operations["restoreTest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/versions/{version_id}/material": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * What the classifier of ai-media reads about a finished Listening test.
         * @description For ai-media, while an `import.classify` job runs. Service token issued by `ai-media` only; any other service
         *     answers 403. `purpose` must be `classify` and `skill` `listening` (422 with the field otherwise). `job_id` must
         *     be the job asked for this version and still waiting, else 404 without a hint; so does a version of a test that
         *     is trashed, withdrawn or not complete. `title` is always null. `user_labels` and `user_label` hold only labels
         *     a person set, so the AI skips them; an AI label is never sent back. `groups[].group` is the group `position`.
         *     No answer, key, option, accepted form or evidence is ever in it. At most 4 parts and 40 groups, under 1 MiB.
         *     The body holds transcript text: never cached, never logged.
         */
        get: operations["getVersionMaterial"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/ai-sections": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Store a Listening lesson written by AI as a test of the person.
         * @description For `ai-media` or `learning` (service token; any other service answers 403). `lesson` is the `output` of a
         *     `listening.compose` job. The test is `ai_made`, `unverified` and private, never among "official". It has one
         *     Listening section with no audio, so it can never be an exam (`MISSING_AUDIO`). The `job_id` is the key of
         *     idempotency: the first call answers 201, a repeat 200 with the same ids and nothing is written twice. The
         *     `Idempotency-Key` header is sent by convention (the house rule for every write); the server never reads it and
         *     keeps `job_id` instead. No event and no log of any text.
         */
        post: operations["createAiSection"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/sections/candidates": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * AI lessons of a level that a learner has not done.
         * @description For `learning` only (service token). The AI lessons of `user_id` of exactly `level`, not trashed or withdrawn,
         *     with no finished attempt of the learner, oldest first. Never another person's lesson. With `audio=ready` only
         *     lessons whose every part with questions has audio.
         */
        get: operations["getSectionCandidates"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/media/links": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Time-limited links to pages or audio.
         * @description All items must belong to the caller. If one does not, the whole call answers 404 and no link is returned.
         */
        post: operations["createMediaLinks"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/snapshots": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Snapshot of a section by version, with no answers.
         * @description For practice. Carries no answer, key, evidence, transcript or word data. `duration_ms` of an audio entry is on the play timeline (what the learner hears); `segments` says how the part is played when it was cut or got a silence.
         *     The snapshot is of the newest complete version of the section, and only when the section belongs to a test of `user_id` (any other case is 404). A withdrawn test answers 410 TEST_WITHDRAWN. 422 carries `errors[]` with one entry per reason of the exam rule (codes MISSING_QUESTIONS, MISSING_ANSWERS, MISSING_AUDIO, EMBEDDED_AUDIO; field `section_id`). The call only reads: `Idempotency-Key` is accepted and ignored.
         */
        post: operations["createSnapshot"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/versions/{version_id}/answers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Effective answers of a version for one user.
         * @description For practice, to grade. The user's own corrections win over the original and AI answers.
         *     An item carries the `evidence` of the question when it has one, with times on the play timeline.
         */
        get: operations["getVersionAnswers"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/sections/{section_id}/transcript": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The transcript and short-lived audio links of a section, for one user.
         * @description For learning. Service token only. Reads the newest complete version of a section of a test `user_id` may read.
         *     Per part the transcript of the first source that has marks, in the order `user`, `book`, `stt`. Sentences without
         *     marks, or whose marks are cut away, are left out; marks are on the play timeline. A section with no sentence left
         *     answers 404 NO_TRANSCRIPT. `audio=true` (the default) adds one short-lived link per part that has audio;
         *     `audio=false` makes no file store call. The body holds transcript text and links: never cached, never logged.
         */
        get: operations["getSectionTranscriptForLearning"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/listening/parts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The Listening parts of a learner's own tests that can be heard.
         * @description For `learning` only (service token). The Listening sections of the tests of `user_id` (finished, not trashed
         *     or withdrawn, AI lessons included) whose newest complete version has a question and audio on `part`. Parts
         *     of sections the learner has not done come first, then the oldest (`done`, `created_at`, `number`,
         *     `section_id`); at most 200. Never cached.
         */
        get: operations["getListeningParts"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/sections/{section_id}/keyword-source": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Sentences of one Listening part to pick words from, without any answer word.
         * @description For `learning` only (service token). Reads the newest complete version of a section of a test of `user_id`.
         *     The transcript sentences of `part` that hold an answer (every sentence of the part when none is marked).
         *     Every word of every accepted answer of the part is removed from the texts, and words that differ from one
         *     only by a plural ending. No transcript: an empty list. A section that is not the user's, trashed or
         *     withdrawn, or a part with no question or no audio: 404. The texts are never cached and never logged.
         */
        get: operations["getKeywordSource"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/transcripts/search": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The places where a word is said in the audio of one user.
         * @description For learning. Service token only. Searches the sentences of the newest complete version of every Listening section
         *     of the finished tests `user_id` owns that are neither deleted nor withdrawn. Per part only the transcript that
         *     `getSectionTranscriptForLearning` reads is searched; sentences cut away from the audio and parts without an audio
         *     file are left out, and the marks of a sentence partly cut away are trimmed to the audio that is kept. Matching is on whole words, ignores case, and takes the regular English endings of the searched
         *     word (study, studies, studied, studying); a phrase of up to 5 words matches consecutive words. Irregular forms are
         *     not found.
         *
         *     The result is random: at most 3 pieces per section, taken one per section in turn, up to `limit`, from at most 20
         *     sections. Marks are positions inside the file behind `audio.url`, not on the play timeline, so no playback plan is
         *     needed. The caller must leave out sections under an open exam: this service knows nothing about exams.
         *
         *     The word, the text and the links are never logged; the answer is never cached.
         */
        get: operations["searchTranscriptClips"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/imports/{import_id}/material": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The transcript sentences and unanswered questions of an import draft, for a job of ai-media.
         * @description For ai-media, while an `import.answer_suggest` job runs. Service token issued by `ai-media` only; any other
         *     service answers 403. The owner is read from the import, never from a parameter. Lists per part the sentences of
         *     the best transcript and the questions that have no `original` or `user` answer (answer groups that accept any
         *     order are left out), each with its `question_hash` and options. No answer and no correct letter is ever in it.
         *     An unknown or completed import answers 404. The body holds transcript text: never cached, never logged.
         */
        get: operations["getImportMaterial"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/sections/{section_id}/transcript": {
        parameters: {
            query?: never;
            header?: never;
            path: {
                section_id: string;
            };
            cookie?: never;
        };
        /**
         * The transcript of a Listening section, to read and correct.
         * @description F03-R05. For the owner of the test only; a section of another person, or an unknown one, answers 404 NOT_FOUND.
         *     Per part the transcript of the first source that has sentences, in the order `user`, `book`, `stt`. Times are on
         *     the source timeline (no cut or silence applied). A word whose recogniser confidence is under 0.60 is
         *     `low_confidence`; a sentence that the owner corrected or confirmed has none. `revision` changes (goes up) at each
         *     correction: send it back as `If-Match` on `PATCH`. A section with no sentence answers 404 NO_TRANSCRIPT. The body
         *     holds transcript text: never cached, never logged.
         */
        get: operations["getSectionTranscriptForEdit"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Correct or confirm sentences of the transcript.
         * @description F03-R05. Owner only (404 for anyone else). Needs `If-Match` with the `revision` of the last read (412
         *     PRECONDITION_FAILED when stale) and `Idempotency-Key`. The first correction of a part copies the best transcript
         *     of the part to a `user` transcript, which from then on wins over `book` and `stt` and is never touched by a
         *     re-run of the import. `edit_sentence` replaces the text (1 to 1000 characters after trimming, split into words on
         *     spaces); with the same number of words each word keeps its times, otherwise the time of the sentence is spread
         *     over the new words evenly; the start and end of the sentence do not change. `edit_sentence` and
         *     `confirm_sentence` give all words of the sentence the confidence 1.0 (the owner read it). 1 to 50 ops, applied in
         *     order in one transaction; `revision` goes up. A `seq` that is not a sentence of the part, or an empty text,
         *     answers 422 with `errors[]`. The text of a correction is never logged. Allowed also on a completed test.
         *
         *     Three ops are only for a part that has an embedded video (a YouTube link) and no audio file; on any other part
         *     they answer 422 `ops[i].part` `NOT_EMBEDDED`. `paste_transcript` replaces the whole `user` transcript of the part
         *     with the pasted text (1 to 200 000 characters after trimming, at most 2 000 sentences; else `TOO_LARGE` or
         *     `INVALID` at `ops[i].text`). A line that is only a time (`m:ss`, `mm:ss`, `h:mm:ss`, also in square brackets) is
         *     the start of the text that follows it, as in the transcript panel of YouTube; the end of a sentence is the start
         *     of the next one and the last sentence has no marks. Text without times is cut at the end of each sentence and at
         *     40 words, and has no marks. `set_sentence_time` gives a sentence of the `user` transcript a start and an end in
         *     milliseconds (0 <= start < end <= 21 600 000); `clear_sentence_time` removes them (a sentence without marks is
         *     not served to the learner).
         */
        patch: operations["editSectionTranscript"];
        trace?: never;
    };
    "/api/v1/questions/{question_id}/answer-override": {
        parameters: {
            query?: never;
            header?: never;
            path: {
                question_id: string;
            };
            cookie?: never;
        };
        get?: never;
        /**
         * Correct the answer of a question for yourself.
         * @description F01-R08. Only the caller is affected. One correction per question and person: a new one supersedes the earlier
         *     one. A question of an "in either order" group answers 422 ANSWER_GROUP for now. A question of a test that is not
         *     the caller's answers 404. Sends `content.answer.corrected.v1` (no answer text) in the same transaction.
         */
        put: operations["putAnswerOverride"];
        post?: never;
        /**
         * Go back to the answer before your correction.
         * @description F01-R08. Supersedes the caller's correction with nothing; the original (or the AI) answer counts again. Answers
         *     404 when the caller has no correction. Sends `content.answer.corrected.v1`.
         */
        delete: operations["deleteAnswerOverride"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/questions/{question_id}/answer-history": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The answers a question has had, with their sources.
         * @description F01-R08. Only the owner of the test may read it (anyone else: 404). Newest first. Lists the original and AI
         *     answers and the caller's own corrections; never another person's correction.
         */
        get: operations["getAnswerHistory"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/content-reports": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Report a fault of a shared test.
         * @description F14-R01. Only a shared, not withdrawn, not deleted test can be reported, or a question of one of its finished
         *     versions. The caller's own test that is not shared answers 409 `NOT_SHARED`; any other test the caller cannot
         *     report answers 404. Sending the same reason for the same target again while the report is open answers 200 with
         *     the same id. A user may send 20 reports in any 24 hours. `suggested_accepted` is only for `wrong_answer`. A
         *     report never hides the test by itself.
         */
        post: operations["createContentReport"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/content/queue": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The open items of the review queue.
         * @description Role moderator or admin, else 403. Ordered by priority (copyright reports first, then questions reported by three
         *     or more people, then contributions, then the rest) and by age inside one priority. No reporter is ever named.
         */
        get: operations["listReviewQueue"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/content/queue/{item_id}": {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the review item. */
                item_id: components["parameters"]["ReviewItemId"];
            };
            cookie?: never;
        };
        /**
         * One open item with its content.
         * @description Role moderator or admin, else 403. An item that was decided, cancelled or never existed answers 404. The sections
         *     are the latest finished versions with the contributor's effective answers; the links to pages and audio expire.
         */
        get: operations["getReviewItem"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/content/queue/{item_id}/claim": {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the review item. */
                item_id: components["parameters"]["ReviewItemId"];
            };
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Take an item for 15 minutes.
         * @description Role moderator or admin, else 403. Claiming an item the caller already holds renews the claim. A live claim of
         *     another moderator answers 409 `ALREADY_CLAIMED`; a decided or cancelled item 409 `ALREADY_DECIDED`.
         */
        post: operations["claimReviewItem"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/content/queue/{item_id}/decision": {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the review item. */
                item_id: components["parameters"]["ReviewItemId"];
            };
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Approve, return or reject an item.
         * @description Role moderator or admin, else 403. The caller must hold the live claim (409 `NOT_CLAIMED`); a closed item answers
         *     409 `ALREADY_DECIDED`. `return` and `reject` need a reason. A contribution also needs `seen_version_ids`, the ids
         *     of the versions the moderator read; when the test has other finished versions now it answers 409
         *     `CONTENT_CHANGED`. Approving a contribution marks the test as shared; returning or rejecting it makes it private.
         *     A report takes `approve` (accepted) or `reject` only and never changes the test. `approve_edited` answers 422
         *     `NOT_AVAILABLE`.
         */
        post: operations["decideReviewItem"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/content/tests/{test_id}/takedown": {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the test. */
                test_id: components["parameters"]["AdminTestId"];
            };
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Hide a shared test after a complaint.
         * @description F11-R03. Role moderator or admin, else 403. Only a shared test (else 404). The test is withdrawn for everybody,
         *     its owner included (410 `WITHDRAWN`), and `content.test.withdrawn.v1` is sent once; taking it down again changes
         *     nothing.
         */
        post: operations["takeDownTest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/content/tests/{test_id}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the test. */
                test_id: components["parameters"]["AdminTestId"];
            };
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Open a withdrawn test again.
         * @description Role moderator or admin, else 403. A withdrawn test becomes visible again and `content.test.restored.v1` is sent
         *     once. A shared test that is not withdrawn answers 204 and sends nothing; any other test answers 404.
         */
        post: operations["reinstateTest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/admin/audit/content": {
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
        get: operations["listContentAudit"];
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
        ImportMaterial: {
            /** @description Revision of the draft the material was read from. */
            draft_revision: number;
            parts: {
                part: number;
                sentences: {
                    /** Format: uuid */
                    id: string;
                    text: string;
                }[];
            }[];
            questions: {
                number: number;
                part: number;
                group: number;
                type: string;
                prompt: string;
                /** @description Hex of the hash of the question; a result is applied only while it still matches. */
                question_hash: string;
                options: {
                    letter: string;
                    text: string;
                }[];
            }[];
        };
        TranscriptClipList: {
            items: components["schemas"]["TranscriptClip"][];
        };
        /** @description `start_ms` and `end_ms` are positions inside the file behind `audio.url`, with `start_ms` < `end_ms`. */
        TranscriptClip: {
            /** Format: uuid */
            test_id: string;
            test_title: string;
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            version_id: string;
            /**
             * Format: uuid
             * @description The same id `getSectionTranscriptForLearning` gives the sentence.
             */
            sentence_id: string;
            part: number;
            text: string;
            /** @description The accent label of the part; a label set by the owner wins over one set by the AI. */
            accent: string | null;
            audio: {
                /** Format: uri */
                url: string;
                /** Format: date-time */
                expires_at: string;
            };
            /** Format: int32 */
            start_ms: number;
            /** Format: int32 */
            end_ms: number;
        };
        /** @description Times are on the play timeline. */
        SectionTranscript: {
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            version_id: string;
            /** @description One entry per part that has an embedded video and no audio file. The video time is the play time of its sentences (no cut, no silence). Always present; optional in the schema so older clients still compile. */
            embeds?: {
                part: number;
                embed: components["schemas"]["Embed"];
            }[];
            audio: {
                part: number;
                /** Format: uri */
                url: string;
                /** Format: date-time */
                expires_at: string;
                /** Format: int32 */
                duration_ms: number;
            }[];
            sentences: components["schemas"]["TranscriptSentence"][];
        };
        TranscriptSentence: {
            /**
             * Format: uuid
             * @description Stable for the same transcript and sentence.
             */
            id: string;
            part: number;
            /** @description Position among the sentences of the part that are given, from 0. */
            index: number;
            text: string;
            speaker: string | null;
            /** Format: int32 */
            start_ms: number;
            /** Format: int32 */
            end_ms: number;
            question_numbers: number[];
            words: {
                text: string;
                /** Format: int32 */
                start_ms: number;
                /** Format: int32 */
                end_ms: number;
                low_confidence: boolean;
            }[];
        };
        EditableTranscript: {
            /** Format: uuid */
            section_id: string;
            revision: number;
            parts: {
                part: number;
                /**
                 * @description The source of the transcript served for the part. The client shows "Other" for an unknown value.
                 * @enum {string}
                 */
                source: "user" | "book" | "stt";
                embed?: components["schemas"]["Embed"];
                sentences: {
                    /** @description Position in the part, from 0. Use it in `edit_sentence` and `confirm_sentence`. */
                    seq: number;
                    text: string;
                    /**
                     * @description Where the sentence came from; `user` for a sentence the owner corrected or confirmed, the source it was copied from for the others.
                     * @enum {string}
                     */
                    source: "user" | "book" | "stt";
                    /**
                     * Format: int32
                     * @description Absent only on a part with an embedded video, for a sentence that has no marks yet.
                     */
                    start_ms?: number;
                    /** Format: int32 */
                    end_ms?: number;
                    words: {
                        text: string;
                        /** Format: int32 */
                        start_ms: number;
                        /** Format: int32 */
                        end_ms: number;
                        low_confidence: boolean;
                    }[];
                }[];
            }[];
        };
        EditTranscriptRequest: {
            ops: (components["schemas"]["OpEditSentence"] | components["schemas"]["OpConfirmSentence"] | components["schemas"]["OpPasteTranscript"] | components["schemas"]["OpSetSentenceTime"] | components["schemas"]["OpClearSentenceTime"])[];
        };
        Embed: {
            /**
             * @description The client shows "Other" for an unknown value.
             * @enum {string}
             */
            provider: "youtube";
            /** @description The video is only embedded. When the embed is blocked the client shows the link `https://www.youtube.com/watch?v=<video_id>` itself. */
            video_id: string;
        };
        OpPasteTranscript: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "paste_transcript";
            part: number;
            text: string;
        };
        OpSetSentenceTime: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "set_sentence_time";
            part: number;
            seq: number;
            /** Format: int32 */
            start_ms: number;
            /** Format: int32 */
            end_ms: number;
        };
        OpClearSentenceTime: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "clear_sentence_time";
            part: number;
            seq: number;
        };
        OpEditSentence: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "edit_sentence";
            part: number;
            seq: number;
            text: string;
        };
        OpConfirmSentence: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "confirm_sentence";
            part: number;
            seq: number;
        };
        AnswerOverrideRequest: {
            /** @description Each 1 to 200 characters after trimming; no repeats ignoring case. */
            accepted: string[];
            note?: string;
        };
        AnswerCorrection: {
            /** Format: uuid */
            correction_id: string;
            /** @description The number of the section version the question belongs to. */
            version: number;
        };
        AnswerHistory: {
            items: {
                /** @enum {string} */
                source: "original" | "ai" | "user";
                accepted: string[];
                note?: string;
                /** Format: date-time */
                created_at: string;
                /** Format: date-time */
                superseded_at?: string;
                mine: boolean;
            }[];
        };
        /**
         * @description Degrees clockwise.
         * @enum {integer}
         */
        Rotation: 0 | 90 | 180 | 270;
        /** @description [x0, y0, x1, y1] as fractions of the page image width and height, origin top left. */
        Bbox: number[];
        CreateUploadRequest: {
            filename: string;
            size_bytes: number;
            sha256: string;
            /**
             * @description More values are added when a task needs them. The client shows "Other" for an unknown value.
             * @enum {string}
             */
            purpose: "import";
        };
        Upload: {
            /** Format: uuid */
            upload_id: string;
            part_size_bytes: number;
            parts: {
                n: number;
                /** Format: uri */
                url: string;
            }[];
            /** Format: date-time */
            expires_at: string;
        };
        UploadState: {
            /** Format: uuid */
            upload_id: string;
            /** @enum {string} */
            state: "open" | "complete" | "cancelled";
            part_size_bytes: number;
            parts_done: number[];
            /** Format: date-time */
            expires_at: string;
        };
        CompleteUploadRequest: {
            etags: {
                n: number;
                etag: string;
            }[];
        };
        UploadedFile: {
            /** Format: uuid */
            file_id: string;
            /**
             * @description The client shows "Other" for an unknown value.
             * @enum {string}
             */
            kind: "pdf" | "word" | "image" | "audio";
            pages?: number;
            /**
             * Format: int32
             * @description Length of the original audio.
             */
            duration_ms?: number;
        };
        CreateImportRequest: {
            /**
             * @description `speaking_set` is built in slice 10. The client shows "Other" for an unknown value.
             * @enum {string}
             */
            kind: "test" | "book" | "speaking_set";
            file_ids: string[];
            /**
             * Format: uri
             * @description A YouTube link. Only the video id is kept and the video is only embedded: nothing is downloaded or fetched. A part with an embed and no audio file is never taken as an exam (`EMBEDDED_AUDIO`).
             */
            youtube_url?: string | null;
            /** @description The Listening part the video belongs to. Absent means part 1. Only with `youtube_url` (else 422 `youtube_part` INVALID). The same files with another part is another import. */
            youtube_part?: number;
        };
        /**
         * @example {
         *       "id": "0192f2a0-0000-7000-8000-000000000001",
         *       "kind": "book",
         *       "state": "aligned",
         *       "selected_tests": [
         *         1
         *       ],
         *       "steps": [
         *         {
         *           "name": "recognized",
         *           "status": "done",
         *           "warnings": 3
         *         },
         *         {
         *           "name": "transcribed",
         *           "status": "failed",
         *           "code": "STT_PROVIDER_DOWN",
         *           "retryable": true
         *         },
         *         {
         *           "name": "checked",
         *           "status": "done",
         *           "skipped": [
         *             {
         *               "file_id": "0192f2a0-0000-7000-8000-0000000000f1",
         *               "code": "WORD_NOT_SUPPORTED_YET"
         *             }
         *           ]
         *         }
         *       ],
         *       "problems": [
         *         {
         *           "slot": 2,
         *           "file_id": "0192f2a0-0000-7000-8000-0000000000f2",
         *           "step": "paged",
         *           "code": "FILE_CORRUPT",
         *           "page": 3,
         *           "fix": "UPLOAD_AGAIN",
         *           "status": "open",
         *           "attempts": 1
         *         }
         *       ],
         *       "sections": {
         *         "listening": {
         *           "questions": 40,
         *           "needs_check": 3
         *         },
         *         "reading": {
         *           "state": "stored_original",
         *           "pages": 38
         *         }
         *       }
         *     }
         */
        ImportState: {
            /** Format: uuid */
            id: string;
            /**
             * @description The client shows "Other" for an unknown value.
             * @enum {string}
             */
            kind: "test" | "book" | "speaking_set";
            /**
             * @description `failed` and `rejected` branch off a step. The client shows "Other" for an unknown value.
             * @enum {string}
             */
            state: "uploaded" | "checked" | "paged" | "tests_detected" | "tests_selected" | "recognized" | "transcribed" | "aligned" | "preview" | "completed" | "failed" | "rejected";
            selected_tests: number[];
            steps: {
                /** @description The client shows "Other" for an unknown value. */
                name: string;
                /**
                 * @description The client shows "Other" for an unknown value.
                 * @enum {string}
                 */
                status: "pending" | "running" | "done" | "failed" | "skipped";
                warnings?: number;
                /** @description Why the step failed or was skipped. Includes `WORD_NOT_SUPPORTED_YET` (every uploaded file is a Word file; the import ends, retryable false) and `IMAGE_UNREADABLE` (a photo is under 600 pixels on a side or cannot be decoded; retryable false), `FILE_CORRUPT` and `FILE_INFECTED` (a file cannot be read or failed the virus scan; retryable false, the file is named in `problems`) and `NO_USABLE_FILE` (every PDF or photo was rejected; the import `state` is `rejected`). The client shows a generic text for an unknown value. */
                code?: string;
                /** @description Files the step left out and why, for example a Word file uploaded with a PDF (`WORD_NOT_SUPPORTED_YET`). Each item holds the `file_id` and a `code`, never a file name. */
                skipped?: {
                    /** Format: uuid */
                    file_id: string;
                    code: string;
                }[];
                retryable?: boolean;
                /** @description Only on `transcribed` and `aligned`: how each audio part went. One failed part does not stop the import; the other parts stay in the draft. */
                parts?: {
                    part: number;
                    /** @enum {string} */
                    status: "done" | "failed";
                    /** @description Why the part failed (a code of the job list). Present only when `status` is `failed`. */
                    code?: string;
                }[];
            }[];
            /** @description The files that went wrong, one entry per slot, so the person can replace just that file with `putImportFile`. Never holds a file name: the client knows the slot and the `file_id`. Absent or empty when no file is bad. */
            problems?: components["schemas"]["ImportProblem"][];
            /** @description Keyed by skill. A skill that is only kept (Reading, Writing, Speaking pages of a whole-exam file) has `state: stored_original` and the number of `pages`; the pages can be moved with `moveImportOriginals`. */
            sections: {
                [key: string]: {
                    state?: string;
                    questions?: number;
                    needs_check?: number;
                    /** @description Pages kept as the original, set together with the state `stored_original`. */
                    pages?: number;
                };
            };
        };
        ImportProblem: {
            /** @description The place of the file in the import (the order of `file_ids`). Use it in `putImportFile`. */
            slot: number;
            /** Format: uuid */
            file_id: string;
            /**
             * @description The step that could not read the file. The client shows "Other" for an unknown value.
             * @enum {string}
             */
            step: "checked" | "paged" | "transcribed";
            /** @description Why the file is bad, for example `FILE_CORRUPT`, `FILE_INFECTED`, `IMAGE_UNREADABLE`, `STT_FAILED`. The client shows a generic text for an unknown value. */
            code: string;
            /** @description The audio part, when the file is an audio file. */
            part?: number;
            /** @description The page of the file where reading stopped, when the job says which one. */
            page?: number;
            /**
             * @description How to fix it, as a code the client translates. `TRY_LATER` is a temporary fault of a provider: use `retryImport`, not `putImportFile`. The client shows a generic text for an unknown value.
             * @enum {string}
             */
            fix: "UPLOAD_AGAIN" | "SCAN_CLEAN_COPY" | "RETAKE_PHOTO" | "UPLOAD_AUDIO_AGAIN" | "TRY_LATER";
            /**
             * @description `open`: the file can be replaced. `rejected`: the file was bad twice and is left out; the good parts stay in the draft and the import can still be completed after the person confirms the warning.
             * @enum {string}
             */
            status: "open" | "rejected";
            /** @description How many files this slot has had (1 for the first one). */
            attempts: number;
        };
        ImportSummary: {
            /** Format: uuid */
            id: string;
            kind: string;
            state: string;
            /** Format: date-time */
            created_at: string;
            /** Format: date-time */
            updated_at: string;
            /**
             * @description True when the draft is not completed and nobody touched it for 90 days. Only a hint to ask the person;
             *     nothing is deleted or sent.
             */
            stale?: boolean;
        };
        /** @description A page of drafts. */
        ImportPage: {
            items: components["schemas"]["ImportSummary"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        DetectedTestList: {
            items: {
                n: number;
                printed_page: number;
                skills: ("listening" | "reading" | "writing" | "speaking")[];
                audio_matched: boolean;
            }[];
        };
        /** @description One recognised word. Times count on the source timeline. */
        TimedWord: {
            text: string;
            /**
             * Format: int32
             * @description Source timeline.
             */
            start_ms: number;
            /**
             * Format: int32
             * @description Source timeline.
             */
            end_ms: number;
            confidence: number;
        };
        /** @description How a part is played. Marks (evidence, sentences, words, cuts, silences) count on the source timeline: the original audio of the part before any cut or silence, files of a part laid end to end in audio-map order. Playing uses this plan: the ordered segments convert a source mark to the time the learner hears (the play timeline). A mark inside a cut-away range has no play time. `play_start_ms`, `play_duration_ms` and `duration_ms` are play times; an edit never moves a stored source mark. */
        PlaybackPlan: {
            /**
             * Format: int32
             * @description Length of the original audio of the part.
             */
            source_duration_ms: number;
            /**
             * Format: int32
             * @description Length of what the learner hears.
             */
            play_duration_ms: number;
            segments: {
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
        AnswerGroup: {
            /** Format: uuid */
            id: string;
            questions: number[];
            accepted_set: string[];
            /** @enum {string} */
            order: "any" | "fixed";
        };
        /**
         * @description One question of a draft. Only the owner of the draft sees answers here; the snapshot never carries them.
         * @example {
         *       "number": 12,
         *       "part": 2,
         *       "question_type": "note_completion",
         *       "prompt": "The tour starts near the ____",
         *       "word_limit": {
         *         "words": 2,
         *         "numbers": 1
         *       },
         *       "answers": {
         *         "effective": {
         *           "source": "original",
         *           "accepted": [
         *             "library",
         *             "the library"
         *           ],
         *           "group": null
         *         },
         *         "ai": null,
         *         "user": null
         *       },
         *       "evidence": {
         *         "text": "...",
         *         "start_ms": 184200,
         *         "end_ms": 188900,
         *         "align_score": 0.93
         *       },
         *       "page_ref": {
         *         "page": 5,
         *         "bbox": [
         *           0.12,
         *           0.41,
         *           0.8,
         *           0.45
         *         ]
         *       },
         *       "flags": [
         *         "NEEDS_CHECK_OCR"
         *       ]
         *     }
         */
        PreviewQuestion: {
            number: number;
            part: number;
            /** @description The client shows "Other" for an unknown value. */
            question_type: string;
            prompt: string;
            word_limit?: {
                words: number;
                numbers: number;
            };
            answers: {
                /** @description `null` while no source has an answer for the question. */
                effective: {
                    /**
                     * @description The client shows "Other" for an unknown value.
                     * @enum {string}
                     */
                    source: "user" | "original" | "ai";
                    accepted: string[];
                    group: components["schemas"]["AnswerGroup"] | null;
                } | null;
                ai: {
                    accepted: string[];
                    note?: string;
                } | null;
                user: {
                    accepted: string[];
                    note?: string;
                } | null;
            };
            evidence?: {
                text: string;
                /**
                 * Format: int32
                 * @description Source timeline.
                 */
                start_ms: number;
                /**
                 * Format: int32
                 * @description Source timeline.
                 */
                end_ms: number;
                align_score: number;
            };
            page_ref?: {
                page: number;
                bbox: components["schemas"]["Bbox"];
            };
            flags?: string[];
        };
        SectionPreview: {
            /** @enum {string} */
            skill: "listening" | "reading" | "writing" | "speaking";
            /** @description Same value as the ETag. */
            revision: number;
            parts: {
                part: number;
                playback: components["schemas"]["PlaybackPlan"];
                embed?: components["schemas"]["Embed"];
                groups: {
                    /** Format: uuid */
                    id: string;
                    kind: string;
                    first_question: number;
                    last_question: number;
                    instruction: string;
                }[];
            }[];
            questions: components["schemas"]["PreviewQuestion"][];
            warnings: {
                /** @description Includes the hints `PAGE_ROTATION_UNSURE` (a photographed page was kept as it is because its orientation could not be told; `page` says which one, the hint is not blocking) and `AI_ANSWERS_UNAVAILABLE` (the background job that proposes answers failed; not blocking), `TRANSCRIPT_NEEDED` (a part has questions and a video but no transcript yet; `part` says which one; not blocking) and `FILE_REJECTED` (a file was bad twice and was left out; `complete` needs `confirm_warnings`). */
                code: string;
                question?: number;
                /** @description The page of the import the hint is about. Set by `PAGE_ROTATION_UNSURE`. */
                page?: number;
                part?: number;
                /** @description An operation that answers the warning; send it with an `op_id`. */
                suggestion?: {
                    /** @enum {string} */
                    op: "insert_silence";
                    /** Format: int32 */
                    at_ms: number;
                    /** Format: int32 */
                    duration_ms: number;
                };
            }[];
        };
        /**
         * @description An edit. `set_audio_cut` keeps the range [start_ms, end_ms) of the source timeline and drops the rest from playing; `insert_silence` puts duration_ms of silence at source position at_ms. Both only change the playback plan.
         * @example {
         *       "op": "set_answer",
         *       "op_id": "0192f2a0-0000-7000-8000-000000000001",
         *       "question": 12,
         *       "accepted": [
         *         "library"
         *       ]
         *     }
         * @example {
         *       "op": "set_audio_cut",
         *       "op_id": "0192f2a0-0000-7000-8000-000000000002",
         *       "part": 1,
         *       "start_ms": 5000,
         *       "end_ms": 600000
         *     }
         * @example {
         *       "op": "insert_silence",
         *       "op_id": "0192f2a0-0000-7000-8000-000000000003",
         *       "part": 1,
         *       "at_ms": 300000,
         *       "duration_ms": 3000
         *     }
         */
        Op: components["schemas"]["OpSetAnswer"] | components["schemas"]["OpSetAudioCut"] | components["schemas"]["OpInsertSilence"] | components["schemas"]["OpClearFlag"] | components["schemas"]["OpDismissHint"];
        OpSetAnswer: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "set_answer";
            /** Format: uuid */
            op_id: string;
            question: number;
            accepted: string[];
        };
        OpSetAudioCut: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "set_audio_cut";
            /** Format: uuid */
            op_id: string;
            part: number;
            /**
             * Format: int32
             * @description Source timeline.
             */
            start_ms: number;
            /**
             * Format: int32
             * @description Source timeline.
             */
            end_ms: number;
        };
        OpInsertSilence: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "insert_silence";
            /** Format: uuid */
            op_id: string;
            part: number;
            /**
             * Format: int32
             * @description Source position where the silence is put.
             */
            at_ms: number;
            /**
             * Format: int32
             * @description Length of the silence.
             */
            duration_ms: number;
        };
        /** @description Hides a suggestion of `warnings` for a part. Undo shows it again. */
        OpDismissHint: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "dismiss_hint";
            /** Format: uuid */
            op_id: string;
            part: number;
            /** @enum {string} */
            code: "NO_READING_TIME";
        };
        OpClearFlag: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "clear_flag";
            /** Format: uuid */
            op_id: string;
            question: number;
            flag: string;
        };
        /** @description A label of a test and who set it. A person's own label wins over the AI's. */
        LabelValue: {
            /** @description A code of the fixed lists of the product. */
            value: string;
            /** @enum {string} */
            source: "user" | "ai" | "import";
        };
        /**
         * @description `none` nothing was asked, `pending` the AI has not answered yet, `done`, or `needs_check` some labels are not
         *     sure or the job failed (no label is invented).
         * @enum {string}
         */
        Classification: "none" | "pending" | "done" | "needs_check";
        SectionPartLabels: {
            part: number;
            context: components["schemas"]["LabelValue"] | null;
            accent: components["schemas"]["LabelValue"] | null;
        };
        SectionGroupLabels: {
            position: number;
            part: number;
            first_question: number;
            last_question: number;
            question_type: components["schemas"]["LabelValue"] | null;
        };
        TestSummary: {
            /** Format: uuid */
            id: string;
            title: string;
            /** @description The client shows "Other" for an unknown value. */
            source: string;
            /** @description The client shows "Other" for an unknown value. */
            trust: string;
            skills: string[];
            /** @description Includes `ai_made` for a lesson written by AI and `classifying` while the AI has not answered. */
            labels: string[];
            /** @description Always present (null when there is no topic); optional in the schema so older clients still compile. */
            topic?: components["schemas"]["LabelValue"] | null;
            /** @description Always present; optional in the schema so older clients still compile. */
            classification?: components["schemas"]["Classification"];
        };
        TestSetSummary: {
            /** Format: uuid */
            id: string;
            title: string;
            test_count: number;
            /** @description The client shows "Other" for an unknown value. */
            source: string;
            /** Format: date-time */
            created_at: string;
        };
        TestSet: components["schemas"]["TestSetSummary"] & {
            tests: components["schemas"]["TestSummary"][];
        };
        /** @description A page of test sets. */
        TestSetPage: {
            items: components["schemas"]["TestSetSummary"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        /** @description A page of tests. */
        TestPage: {
            items: components["schemas"]["TestSummary"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        TestDetail: {
            /** @description Always present (null when there is no topic); optional in the schema so older clients still compile. */
            topic?: components["schemas"]["LabelValue"] | null;
            /** @description Always present; optional in the schema so older clients still compile. */
            classification?: components["schemas"]["Classification"];
            /** Format: uuid */
            id: string;
            title: string;
            /** @description The client shows "Other" for an unknown value. */
            source: string;
            /** @description The client shows "Other" for an unknown value. */
            trust: string;
            labels: string[];
            /** @enum {string} */
            visibility: "private" | "contribute";
            /** @description Reading, Writing and Speaking pages kept as originals from a whole-exam file. Counts only: never a file id or a name. No section exists for them until their slices ship. Always present; optional in the schema so older clients still compile. */
            stored_originals?: {
                /** @enum {string} */
                skill: "reading" | "writing" | "speaking";
                pages: number;
            }[];
            sections: {
                /** @description One entry per part that has questions (Listening only for now). */
                parts?: components["schemas"]["SectionPartLabels"][];
                /**
                 * @description The question groups of the newest complete version. A group is named by `first_question`, which
                 *     stays the same when a new version of the section is made.
                 */
                groups?: components["schemas"]["SectionGroupLabels"][];
                /**
                 * Format: uuid
                 * @description The section to name in `createAttempt` (`target.id`).
                 */
                id: string;
                /** @enum {string} */
                skill: "listening" | "reading" | "writing" | "speaking";
                complete: boolean;
                exam_allowed: boolean;
                reasons: string[];
            }[];
        };
        /** @enum {string} */
        ReportReason: "copyright" | "wrong_answer" | "wrong_content" | "bad_audio" | "other";
        ContentReportRequest: {
            target: {
                /** @enum {string} */
                type: "test" | "question";
                /** Format: uuid */
                id: string;
            };
            reason: components["schemas"]["ReportReason"];
            detail?: string;
            suggested_accepted?: string[];
        };
        ContentReportCreated: {
            /** Format: uuid */
            report_id: string;
        };
        ReviewQueuePage: {
            items: components["schemas"]["ReviewQueueItem"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        ReviewQueueItem: {
            /** Format: uuid */
            id: string;
            /** @enum {string} */
            kind: "contribution" | "report";
            priority: number;
            /** Format: uuid */
            test_id: string;
            test_title: string;
            /** @enum {string} */
            target_type: "test" | "question";
            /** Format: uuid */
            target_id: string;
            report_count: number;
            reasons: components["schemas"]["ReportReason"][];
            /**
             * Format: date-time
             * @description Set only while somebody holds a live claim.
             */
            claimed_until: string | null;
            claimed_by_me: boolean;
            claimed_by_other: boolean;
            /** Format: date-time */
            created_at: string;
        };
        ReviewItemDetail: {
            /** Format: uuid */
            id: string;
            /** @enum {string} */
            kind: "contribution" | "report";
            priority: number;
            /** Format: uuid */
            test_id: string;
            test_title: string;
            /** @enum {string} */
            target_type: "test" | "question";
            /** Format: uuid */
            target_id: string;
            report_count: number;
            reasons: components["schemas"]["ReportReason"][];
            /**
             * Format: date-time
             * @description Set only while somebody holds a live claim.
             */
            claimed_until: string | null;
            claimed_by_me: boolean;
            claimed_by_other: boolean;
            /** Format: date-time */
            created_at: string;
            reports: components["schemas"]["ReviewReport"][];
            sections: components["schemas"]["ReviewSection"][];
            media: components["schemas"]["ReviewMedia"][];
        };
        ReviewReport: {
            reason: components["schemas"]["ReportReason"];
            detail: string | null;
            suggested_accepted: string[] | null;
            /** Format: date-time */
            created_at: string;
        };
        ReviewSection: {
            /** Format: uuid */
            section_id: string;
            /** @enum {string} */
            skill: "listening" | "reading" | "writing" | "speaking";
            /** Format: uuid */
            version_id: string;
            preview: components["schemas"]["SectionPreview"];
        };
        ReviewMedia: {
            /** @enum {string} */
            kind: "page" | "audio";
            /** @description `part-<n>` or `part-<n>-<position>` for audio, `page-<n>` for the n-th page of the original files, counted in reading order. */
            label: string;
            url: string;
            /** Format: date-time */
            expires_at: string;
        };
        ReviewClaim: {
            /** Format: date-time */
            claimed_until: string;
        };
        ReviewDecisionRequest: {
            /** @enum {string} */
            decision: "approve" | "approve_edited" | "return" | "reject";
            reason?: string;
            seen_version_ids?: string[];
        };
        ReviewDecisionResult: {
            /** Format: uuid */
            item_id: string;
            /** @enum {string} */
            state: "approved" | "returned" | "rejected";
        };
        TakedownRequest: {
            reason: string;
        };
        UpdateTestRequest: {
            title?: string;
            /** @enum {string} */
            visibility?: "private" | "contribute";
            labels?: {
                /** @description A topic code; `null` clears the person's label. */
                topic?: string | null;
                parts?: {
                    part: number;
                    context?: string | null;
                    accent?: string | null;
                }[];
                groups?: {
                    first_question: number;
                    question_type?: string | null;
                }[];
            };
        };
        TrashedTest: {
            /** Format: uuid */
            id: string;
            title: string;
            source: string;
            skills: string[];
            /** Format: date-time */
            deleted_at: string;
            /**
             * Format: date-time
             * @description When the test is deleted for good (30 days after `deleted_at`).
             */
            purge_at: string;
        };
        TrashedTestPage: {
            items: components["schemas"]["TrashedTest"][];
            next_cursor: string | null;
            has_more: boolean;
        };
        VersionMaterial: {
            /** Format: uuid */
            version_id: string;
            /** @enum {string} */
            skill: "listening";
            title: null;
            user_labels: {
                topic: string | null;
            };
            parts: {
                part: number;
                user_labels: {
                    context: string | null;
                    accent: string | null;
                };
                sentences: {
                    index: number;
                    text: string;
                }[];
            }[];
            groups: {
                /** @description The `position` of the group in the version. */
                group: number;
                part: number;
                first_number: number;
                last_number: number;
                instruction: string;
                user_label: string | null;
                samples: string[];
            }[];
        };
        CreateAiSectionRequest: {
            /** Format: uuid */
            user_id: string;
            /**
             * Format: uuid
             * @description The id of the `listening.compose` job; the key of idempotency.
             */
            job_id: string;
            lesson: components["schemas"]["ListeningLesson"];
        };
        /** @description The output `listening_lesson@1` of a `listening.compose` job. */
        ListeningLesson: {
            /** @enum {string} */
            origin: "ai_composed";
            level: number;
            /** @enum {integer} */
            part: 1;
            context: string;
            accent: string;
            topic?: string;
            title?: string;
            speakers: {
                id: string;
                role?: string;
            }[];
            sentences: {
                index: number;
                speaker: string;
                text: string;
            }[];
            groups: {
                /** @enum {string} */
                type: "form_completion" | "note_completion" | "sentence_completion" | "table_completion";
                instruction: string;
                word_limit?: number;
                questions: {
                    number: number;
                    prompt: string;
                    answer: string;
                    accepted?: string[];
                    evidence: number[];
                }[];
            }[];
            /** @description Kept for the record; not stored. */
            checks?: Record<string, never>;
        };
        AiSectionCreated: {
            /** Format: uuid */
            test_id: string;
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            version_id: string;
        };
        ListeningParts: {
            items: {
                /** Format: uuid */
                test_id: string;
                /** Format: uuid */
                section_id: string;
                /** Format: uuid */
                version_id: string;
                /** @enum {string} */
                source: "own" | "ai_made";
                /** @description Only for an AI lesson. */
                level: number | null;
                has_transcript: boolean;
                /** @description The learner has finished an attempt on this section. */
                done: boolean;
                /** Format: date-time */
                created_at: string;
                /** @description The number of the test in its book. */
                number: number | null;
            }[];
        };
        KeywordSource: {
            /** Format: uuid */
            section_id: string;
            /** Format: uuid */
            version_id: string;
            sentences: {
                /** Format: uuid */
                id: string;
                text: string;
            }[];
        };
        SectionCandidates: {
            items: {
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
                topic?: string;
                context?: string;
                accent?: string;
                /** @enum {string} */
                audio: "ready" | "missing";
                /** Format: date-time */
                created_at: string;
            }[];
        };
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
        /** @description A section by version for practice. It never carries answers, keys, evidence, transcripts or words. Audio times are on the play timeline. */
        Snapshot: {
            /** Format: uuid */
            version_id: string;
            /** Format: uuid */
            test_id: string;
            /** Format: uuid */
            section_id: string;
            /** @enum {string} */
            skill: "listening" | "reading" | "writing" | "speaking";
            /**
             * @description Where the test came from.
             * @enum {string}
             */
            source_kind?: "official" | "practice" | "user_upload" | "ai_made";
            /**
             * @description How far the content of the test can be trusted.
             * @enum {string}
             */
            trust?: "official" | "recalled" | "unverified";
            parts: {
                part: number;
                title?: string;
                /** @description The topic label of the part (the owner's label wins over the AI's). Absent when none. */
                topic?: string;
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
        VersionAnswers: {
            /** Format: uuid */
            version_id: string;
            items: {
                /** Format: uuid */
                question_id: string;
                number: number;
                accepted: string[];
                group?: components["schemas"]["AnswerGroup"];
                /**
                 * @description The client shows "Other" for an unknown value.
                 * @enum {string}
                 */
                source: "user" | "original" | "ai";
                rule: string;
                /** @description Play timeline. Omitted when the question has no evidence. Both times or none. */
                evidence?: {
                    text: string;
                    /** Format: int32 */
                    start_ms?: number;
                    /** Format: int32 */
                    end_ms?: number;
                };
            }[];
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
        /** @description Page size. */
        Limit: number;
        /** @description The `next_cursor` of the previous page. */
        Cursor: string;
        /** @description Id of the review item. */
        ReviewItemId: string;
        /** @description Id of the test. */
        AdminTestId: string;
    };
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    contentHealth: {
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
    createUpload: {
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
                 *       "filename": "cambridge-19.pdf",
                 *       "size_bytes": 52428800,
                 *       "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                 *       "purpose": "import"
                 *     }
                 */
                "application/json": components["schemas"]["CreateUploadRequest"];
            };
        };
        responses: {
            /** @description The upload is open. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "upload_id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "part_size_bytes": 8388608,
                     *       "parts": [
                     *         {
                     *           "n": 1,
                     *           "url": "https://files.example.test/u/1"
                     *         },
                     *         {
                     *           "n": 2,
                     *           "url": "https://files.example.test/u/2"
                     *         }
                     *       ],
                     *       "expires_at": "2026-11-26T08:00:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["Upload"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            /** @description The file is larger than the limit. */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The file is too large.",
                     *       "status": 413,
                     *       "code": "FILE_TOO_LARGE",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The file type is not accepted. */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "This file type is not accepted.",
                     *       "status": 415,
                     *       "code": "UNSUPPORTED_FILE_TYPE",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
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
    getUpload: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the upload. A record that is not the caller's answers 404. */
                upload_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The state of the upload. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "upload_id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "state": "open",
                     *       "part_size_bytes": 8388608,
                     *       "parts_done": [
                     *         1,
                     *         2
                     *       ],
                     *       "expires_at": "2026-11-26T08:00:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["UploadState"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    cancelUpload: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the upload. A record that is not the caller's answers 404. */
                upload_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The upload is cancelled. */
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
            /** @description The upload is used by an import. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The file is used by an import.",
                     *       "status": 409,
                     *       "code": "IN_USE",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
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
    completeUpload: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the upload. A record that is not the caller's answers 404. */
                upload_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "etags": [
                 *         {
                 *           "n": 1,
                 *           "etag": "9b2cf535f27731c974343645a3985328"
                 *         },
                 *         {
                 *           "n": 2,
                 *           "etag": "5d41402abc4b2a76b9719d911017c592"
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["CompleteUploadRequest"];
            };
        };
        responses: {
            /** @description The file is stored. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "file_id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "kind": "pdf",
                     *       "pages": 312
                     *     }
                     */
                    "application/json": components["schemas"]["UploadedFile"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description A part is missing. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "Some parts are missing.",
                     *       "status": 409,
                     *       "code": "PARTS_MISSING",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000",
                     *       "errors": [
                     *         {
                     *           "field": "etags[3]",
                     *           "code": "MISSING"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The real file type differs from the one declared. */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The file is not what its name says.",
                     *       "status": 415,
                     *       "code": "TYPE_MISMATCH",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The file cannot be used. */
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
    listImports: {
        parameters: {
            query?: {
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description The `next_cursor` of the previous page. */
                cursor?: components["parameters"]["Cursor"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of drafts. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000001",
                     *           "kind": "book",
                     *           "state": "aligned",
                     *           "created_at": "2026-11-26T08:00:00Z",
                     *           "updated_at": "2026-11-26T09:00:00Z"
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["ImportPage"];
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
    createImport: {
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
                 *       "kind": "book",
                 *       "file_ids": [
                 *         "0192f2a0-0000-7000-8000-000000000002",
                 *         "0192f2a0-0000-7000-8000-000000000003"
                 *       ],
                 *       "youtube_url": null
                 *     }
                 */
                "application/json": components["schemas"]["CreateImportRequest"];
            };
        };
        responses: {
            /** @description The import was accepted. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "kind": "book",
                     *       "state": "aligned",
                     *       "selected_tests": [
                     *         1
                     *       ],
                     *       "steps": [
                     *         {
                     *           "name": "recognized",
                     *           "status": "done",
                     *           "warnings": 3
                     *         },
                     *         {
                     *           "name": "transcribed",
                     *           "status": "failed",
                     *           "code": "STT_PROVIDER_DOWN",
                     *           "retryable": true
                     *         }
                     *       ],
                     *       "sections": {
                     *         "listening": {
                     *           "questions": 40,
                     *           "needs_check": 3
                     *         },
                     *         "reading": {
                     *           "state": "stored_original"
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["ImportState"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The same files were imported before. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "These files were imported before.",
                     *       "status": 409,
                     *       "code": "DUPLICATE_IMPORT",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000",
                     *       "existing_import_id": "0192f2a0-0000-7000-8000-000000000003"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The files cannot be imported. */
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
    getImport: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The import. */
            200: {
                headers: {
                    /** @description Revision of the import state. */
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "kind": "book",
                     *       "state": "aligned",
                     *       "selected_tests": [
                     *         1
                     *       ],
                     *       "steps": [
                     *         {
                     *           "name": "recognized",
                     *           "status": "done",
                     *           "warnings": 3
                     *         },
                     *         {
                     *           "name": "transcribed",
                     *           "status": "failed",
                     *           "code": "STT_PROVIDER_DOWN",
                     *           "retryable": true
                     *         }
                     *       ],
                     *       "sections": {
                     *         "listening": {
                     *           "questions": 40,
                     *           "needs_check": 3
                     *         },
                     *         "reading": {
                     *           "state": "stored_original"
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["ImportState"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    deleteImport: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The draft is gone. */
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
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listDetectedTests: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The tests found. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "n": 1,
                     *           "printed_page": 8,
                     *           "skills": [
                     *             "listening",
                     *             "reading"
                     *           ],
                     *           "audio_matched": true
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["DetectedTestList"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The detection step has not finished. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The step has not finished yet.",
                     *       "status": 409,
                     *       "code": "NOT_READY",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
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
    selectTests: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "tests": [
                 *         1,
                 *         2
                 *       ]
                 *     }
                 */
                "application/json": {
                    tests: number[];
                };
            };
        };
        responses: {
            /** @description The choice was accepted. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "kind": "book",
                     *       "state": "aligned",
                     *       "selected_tests": [
                     *         1
                     *       ],
                     *       "steps": [
                     *         {
                     *           "name": "recognized",
                     *           "status": "done",
                     *           "warnings": 3
                     *         },
                     *         {
                     *           "name": "transcribed",
                     *           "status": "failed",
                     *           "code": "STT_PROVIDER_DOWN",
                     *           "retryable": true
                     *         }
                     *       ],
                     *       "sections": {
                     *         "listening": {
                     *           "questions": 40,
                     *           "needs_check": 3
                     *         },
                     *         "reading": {
                     *           "state": "stored_original"
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["ImportState"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getAudioMap: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The map as it stands. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "confirmed": false,
                     *       "items": [
                     *         {
                     *           "file_id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "filename": "t1_audio1.mp3",
                     *           "duration_ms": 612000,
                     *           "test": 1,
                     *           "part": 1,
                     *           "origin": "suggested"
                     *         },
                     *         {
                     *           "file_id": "0192f2a0-0000-7000-8000-000000000003",
                     *           "filename": "intro.mp3",
                     *           "test": null,
                     *           "part": null,
                     *           "origin": "none"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": {
                        /** @description True when at least one file has a confirmed test and part. */
                        confirmed: boolean;
                        items: {
                            /** Format: uuid */
                            file_id: string;
                            filename: string;
                            /**
                             * Format: int32
                             * @description Left out while the length of the file is not known.
                             */
                            duration_ms?: number;
                            test: number | null;
                            part: number | null;
                            /** @enum {string} */
                            origin: "confirmed" | "suggested" | "none";
                        }[];
                    };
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
    setAudioMap: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "items": [
                 *         {
                 *           "file_id": "0192f2a0-0000-7000-8000-000000000002",
                 *           "test": 1,
                 *           "part": 1
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": {
                    items: {
                        /** Format: uuid */
                        file_id: string;
                        test: number;
                        part: number;
                    }[];
                };
            };
        };
        responses: {
            /** @description The confirmed map. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "file_id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "test": 1,
                     *           "part": 1
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": {
                        items: {
                            /** Format: uuid */
                            file_id: string;
                            test: number;
                            part: number;
                        }[];
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description A part is given twice. */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "A part is given twice.",
                     *       "status": 422,
                     *       "code": "PART_DUPLICATED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000",
                     *       "errors": [
                     *         {
                     *           "field": "items[1]",
                     *           "code": "PART_DUPLICATED"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getImportPage: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
                /** @description Page number of the imported file, counted from 1. */
                n: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A link to the page image. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "url": "https://files.example.test/p/5",
                     *       "expires_at": "2026-11-26T08:00:00Z",
                     *       "printed_number": "12",
                     *       "rotation": 0
                     *     }
                     */
                    "application/json": {
                        /** Format: uri */
                        url: string;
                        /** Format: date-time */
                        expires_at: string;
                        /** @description Number printed on the page, if one was read. */
                        printed_number: string | null;
                        rotation: components["schemas"]["Rotation"];
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getImportSection: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
                /** @description Skill of the section. A skill the import does not contain answers 404. */
                skill: "listening" | "reading" | "writing" | "speaking";
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The section preview. */
            200: {
                headers: {
                    /** @description Revision of the section draft. Send it back as If-Match when editing. */
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "skill": "listening",
                     *       "revision": 7,
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "playback": {
                     *             "source_duration_ms": 612000,
                     *             "play_duration_ms": 615000,
                     *             "segments": [
                     *               {
                     *                 "kind": "audio",
                     *                 "source_start_ms": 0,
                     *                 "source_end_ms": 300000,
                     *                 "play_start_ms": 0,
                     *                 "duration_ms": 300000
                     *               },
                     *               {
                     *                 "kind": "silence",
                     *                 "play_start_ms": 300000,
                     *                 "duration_ms": 3000
                     *               },
                     *               {
                     *                 "kind": "audio",
                     *                 "source_start_ms": 300000,
                     *                 "source_end_ms": 612000,
                     *                 "play_start_ms": 303000,
                     *                 "duration_ms": 312000
                     *               }
                     *             ]
                     *           },
                     *           "groups": [
                     *             {
                     *               "id": "0192f2a0-0000-7000-8000-000000000001",
                     *               "kind": "note_completion",
                     *               "first_question": 11,
                     *               "last_question": 16,
                     *               "instruction": "Write NO MORE THAN TWO WORDS for each answer."
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "questions": [
                     *         {
                     *           "number": 12,
                     *           "part": 2,
                     *           "question_type": "note_completion",
                     *           "prompt": "The tour starts near the ____",
                     *           "word_limit": {
                     *             "words": 2,
                     *             "numbers": 1
                     *           },
                     *           "answers": {
                     *             "effective": {
                     *               "source": "original",
                     *               "accepted": [
                     *                 "library",
                     *                 "the library"
                     *               ],
                     *               "group": null
                     *             },
                     *             "ai": null,
                     *             "user": null
                     *           },
                     *           "evidence": {
                     *             "text": "...",
                     *             "start_ms": 184200,
                     *             "end_ms": 188900,
                     *             "align_score": 0.93
                     *           },
                     *           "page_ref": {
                     *             "page": 5,
                     *             "bbox": [
                     *               0.12,
                     *               0.41,
                     *               0.8,
                     *               0.45
                     *             ]
                     *           },
                     *           "flags": [
                     *             "NEEDS_CHECK_OCR"
                     *           ]
                     *         }
                     *       ],
                     *       "warnings": [
                     *         {
                     *           "code": "NEEDS_CHECK_OCR",
                     *           "question": 12
                     *         },
                     *         {
                     *           "code": "PAGE_ROTATION_UNSURE",
                     *           "page": 5
                     *         },
                     *         {
                     *           "code": "NO_READING_TIME",
                     *           "part": 2,
                     *           "suggestion": {
                     *             "op": "insert_silence",
                     *             "at_ms": 12000,
                     *             "duration_ms": 30000
                     *           }
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SectionPreview"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The section is not ready yet. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The step has not finished yet.",
                     *       "status": 409,
                     *       "code": "NOT_READY",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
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
    editImportSection: {
        parameters: {
            query?: never;
            header: {
                /** @description The ETag of the section as last read. */
                "If-Match": string;
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
                /** @description Skill of the section. A skill the import does not contain answers 404. */
                skill: "listening" | "reading" | "writing" | "speaking";
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "ops": [
                 *         {
                 *           "op": "set_answer",
                 *           "op_id": "0192f2a0-0000-7000-8000-000000000001",
                 *           "question": 12,
                 *           "accepted": [
                 *             "library"
                 *           ]
                 *         },
                 *         {
                 *           "op": "set_audio_cut",
                 *           "op_id": "0192f2a0-0000-7000-8000-000000000002",
                 *           "part": 1,
                 *           "start_ms": 5000,
                 *           "end_ms": 600000
                 *         },
                 *         {
                 *           "op": "insert_silence",
                 *           "op_id": "0192f2a0-0000-7000-8000-000000000003",
                 *           "part": 1,
                 *           "at_ms": 300000,
                 *           "duration_ms": 3000
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": {
                    ops: components["schemas"]["Op"][];
                };
            };
        };
        responses: {
            /** @description The section after the edit. */
            200: {
                headers: {
                    /** @description Revision of the section draft. Send it back as If-Match when editing. */
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "skill": "listening",
                     *       "revision": 7,
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "playback": {
                     *             "source_duration_ms": 612000,
                     *             "play_duration_ms": 598000,
                     *             "segments": [
                     *               {
                     *                 "kind": "audio",
                     *                 "source_start_ms": 5000,
                     *                 "source_end_ms": 300000,
                     *                 "play_start_ms": 0,
                     *                 "duration_ms": 295000
                     *               },
                     *               {
                     *                 "kind": "silence",
                     *                 "play_start_ms": 295000,
                     *                 "duration_ms": 3000
                     *               },
                     *               {
                     *                 "kind": "audio",
                     *                 "source_start_ms": 300000,
                     *                 "source_end_ms": 600000,
                     *                 "play_start_ms": 298000,
                     *                 "duration_ms": 300000
                     *               }
                     *             ]
                     *           },
                     *           "groups": [
                     *             {
                     *               "id": "0192f2a0-0000-7000-8000-000000000001",
                     *               "kind": "note_completion",
                     *               "first_question": 11,
                     *               "last_question": 16,
                     *               "instruction": "Write NO MORE THAN TWO WORDS for each answer."
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "questions": [
                     *         {
                     *           "number": 12,
                     *           "part": 2,
                     *           "question_type": "note_completion",
                     *           "prompt": "The tour starts near the ____",
                     *           "word_limit": {
                     *             "words": 2,
                     *             "numbers": 1
                     *           },
                     *           "answers": {
                     *             "effective": {
                     *               "source": "original",
                     *               "accepted": [
                     *                 "library",
                     *                 "the library"
                     *               ],
                     *               "group": null
                     *             },
                     *             "ai": null,
                     *             "user": null
                     *           },
                     *           "evidence": {
                     *             "text": "...",
                     *             "start_ms": 184200,
                     *             "end_ms": 188900,
                     *             "align_score": 0.93
                     *           },
                     *           "page_ref": {
                     *             "page": 5,
                     *             "bbox": [
                     *               0.12,
                     *               0.41,
                     *               0.8,
                     *               0.45
                     *             ]
                     *           },
                     *           "flags": [
                     *             "NEEDS_CHECK_OCR"
                     *           ]
                     *         }
                     *       ],
                     *       "warnings": [
                     *         {
                     *           "code": "NEEDS_CHECK_OCR",
                     *           "question": 12
                     *         },
                     *         {
                     *           "code": "NO_READING_TIME",
                     *           "part": 2,
                     *           "suggestion": {
                     *             "op": "insert_silence",
                     *             "at_ms": 12000,
                     *             "duration_ms": 30000
                     *           }
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SectionPreview"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The section changed since it was read. */
            412: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The section changed; read it again.",
                     *       "status": 412,
                     *       "code": "PRECONDITION_FAILED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description An operation is invalid. */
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
    undoImportSection: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
                /** @description Skill of the section. A skill the import does not contain answers 404. */
                skill: "listening" | "reading" | "writing" | "speaking";
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The section after the undo. */
            200: {
                headers: {
                    /** @description Revision of the section draft. Send it back as If-Match when editing. */
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "skill": "listening",
                     *       "revision": 7,
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "playback": {
                     *             "source_duration_ms": 612000,
                     *             "play_duration_ms": 615000,
                     *             "segments": [
                     *               {
                     *                 "kind": "audio",
                     *                 "source_start_ms": 0,
                     *                 "source_end_ms": 300000,
                     *                 "play_start_ms": 0,
                     *                 "duration_ms": 300000
                     *               },
                     *               {
                     *                 "kind": "silence",
                     *                 "play_start_ms": 300000,
                     *                 "duration_ms": 3000
                     *               },
                     *               {
                     *                 "kind": "audio",
                     *                 "source_start_ms": 300000,
                     *                 "source_end_ms": 612000,
                     *                 "play_start_ms": 303000,
                     *                 "duration_ms": 312000
                     *               }
                     *             ]
                     *           },
                     *           "groups": [
                     *             {
                     *               "id": "0192f2a0-0000-7000-8000-000000000001",
                     *               "kind": "note_completion",
                     *               "first_question": 11,
                     *               "last_question": 16,
                     *               "instruction": "Write NO MORE THAN TWO WORDS for each answer."
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "questions": [
                     *         {
                     *           "number": 12,
                     *           "part": 2,
                     *           "question_type": "note_completion",
                     *           "prompt": "The tour starts near the ____",
                     *           "word_limit": {
                     *             "words": 2,
                     *             "numbers": 1
                     *           },
                     *           "answers": {
                     *             "effective": {
                     *               "source": "original",
                     *               "accepted": [
                     *                 "library",
                     *                 "the library"
                     *               ],
                     *               "group": null
                     *             },
                     *             "ai": null,
                     *             "user": null
                     *           },
                     *           "evidence": {
                     *             "text": "...",
                     *             "start_ms": 184200,
                     *             "end_ms": 188900,
                     *             "align_score": 0.93
                     *           },
                     *           "page_ref": {
                     *             "page": 5,
                     *             "bbox": [
                     *               0.12,
                     *               0.41,
                     *               0.8,
                     *               0.45
                     *             ]
                     *           },
                     *           "flags": [
                     *             "NEEDS_CHECK_OCR"
                     *           ]
                     *         }
                     *       ],
                     *       "warnings": [
                     *         {
                     *           "code": "NEEDS_CHECK_OCR",
                     *           "question": 12
                     *         },
                     *         {
                     *           "code": "NO_READING_TIME",
                     *           "part": 2,
                     *           "suggestion": {
                     *             "op": "insert_silence",
                     *             "at_ms": 12000,
                     *             "duration_ms": 30000
                     *           }
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SectionPreview"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description There is nothing to undo. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "There is nothing to undo.",
                     *       "status": 409,
                     *       "code": "NOTHING_TO_UNDO",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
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
    retryImport: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "step": "transcribed",
                 *       "skill": "listening"
                 *     }
                 */
                "application/json": {
                    step: string;
                    /** @enum {string} */
                    skill?: "listening" | "reading" | "writing" | "speaking";
                };
            };
        };
        responses: {
            /** @description The retry was accepted. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "kind": "book",
                     *       "state": "aligned",
                     *       "selected_tests": [
                     *         1
                     *       ],
                     *       "steps": [
                     *         {
                     *           "name": "recognized",
                     *           "status": "done",
                     *           "warnings": 3
                     *         },
                     *         {
                     *           "name": "transcribed",
                     *           "status": "failed",
                     *           "code": "STT_PROVIDER_DOWN",
                     *           "retryable": true
                     *         }
                     *       ],
                     *       "sections": {
                     *         "listening": {
                     *           "questions": 40,
                     *           "needs_check": 3
                     *         },
                     *         "reading": {
                     *           "state": "stored_original"
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["ImportState"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The step did not fail. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "This step did not fail.",
                     *       "status": 409,
                     *       "code": "STEP_NOT_FAILED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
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
    putImportFile: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                import_id: string;
                /** @description The `slot` of an entry of `problems`. */
                slot: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "file_id": "0192f2a0-0000-7000-8000-0000000000f3"
                 *     }
                 */
                "application/json": {
                    /** Format: uuid */
                    file_id: string;
                };
            };
        };
        responses: {
            /** @description The file was replaced. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "kind": "test",
                     *       "state": "paged",
                     *       "selected_tests": [],
                     *       "steps": [
                     *         {
                     *           "name": "checked",
                     *           "status": "done"
                     *         },
                     *         {
                     *           "name": "paged",
                     *           "status": "pending"
                     *         }
                     *       ],
                     *       "sections": {}
                     *     }
                     */
                    "application/json": components["schemas"]["ImportState"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The slot has no open problem (`NO_PROBLEM`), or the new files are the same as another import's (`DUPLICATE_IMPORT`, with `existing_import_id`). */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "This file has no problem to fix.",
                     *       "status": 409,
                     *       "code": "NO_PROBLEM",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description `REJECTED_AGAIN`: the slot is already rejected, the new file has the same SHA-256 as the old one, or it is infected. `WRONG_KIND` (field `file_id`): the new file is not of the same family as the old one. */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "This file was already tried.",
                     *       "status": 422,
                     *       "code": "REJECTED_AGAIN",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    moveImportOriginals: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                import_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "moves": [
                 *         {
                 *           "page": 12,
                 *           "skill": "writing"
                 *         },
                 *         {
                 *           "page": 30,
                 *           "skill": "none"
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": {
                    moves: {
                        page: number;
                        /** @enum {string} */
                        skill: "reading" | "writing" | "speaking" | "none";
                    }[];
                };
            };
        };
        responses: {
            /** @description The pages were moved. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "kind": "test",
                     *       "state": "recognized",
                     *       "selected_tests": [],
                     *       "steps": [
                     *         {
                     *           "name": "recognized",
                     *           "status": "done"
                     *         }
                     *       ],
                     *       "sections": {
                     *         "listening": {
                     *           "questions": 40,
                     *           "needs_check": 3
                     *         },
                     *         "reading": {
                     *           "state": "stored_original",
                     *           "pages": 17
                     *         },
                     *         "writing": {
                     *           "state": "stored_original",
                     *           "pages": 3
                     *         }
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["ImportState"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The import is not a draft any more. */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "This import is already completed.",
                     *       "status": 409,
                     *       "code": "NOT_A_DRAFT",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A move is not valid (field `moves[i].page` code `OUT_OF_RANGE` or `PAGE_IS_LISTENING`, `moves[i].skill` code `INVALID`). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "A page is a Listening page.",
                     *       "status": 422,
                     *       "code": "VALIDATION_FAILED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000",
                     *       "errors": [
                     *         {
                     *           "field": "moves[0].page",
                     *           "code": "PAGE_IS_LISTENING"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    completeImport: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the import draft. A record that is not the caller's answers 404. */
                import_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "visibility": "private",
                 *       "confirm_warnings": true
                 *     }
                 */
                "application/json": {
                    /** @enum {string} */
                    visibility: "private" | "contribute";
                    confirm_warnings: boolean;
                };
            };
        };
        responses: {
            /** @description The tests were made. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "test_ids": [
                     *         "0192f2a0-0000-7000-8000-000000000001"
                     *       ]
                     *     }
                     */
                    "application/json": {
                        test_ids: string[];
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The import cannot be finished. */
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
    listTestSets: {
        parameters: {
            query?: {
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description The `next_cursor` of the previous page. */
                cursor?: components["parameters"]["Cursor"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of test sets. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000001",
                     *           "title": "Cambridge 19",
                     *           "test_count": 4,
                     *           "source": "user_import",
                     *           "created_at": "2026-11-26T08:00:00Z"
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["TestSetPage"];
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
    getTestSet: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the test set. A record the caller may not see answers 404. */
                test_set_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The test set. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "title": "Cambridge 19",
                     *       "test_count": 1,
                     *       "source": "user_import",
                     *       "created_at": "2026-11-26T08:00:00Z",
                     *       "tests": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "title": "Test 1",
                     *           "source": "user_import",
                     *           "trust": "unverified",
                     *           "skills": [
                     *             "listening",
                     *             "reading"
                     *           ],
                     *           "labels": [
                     *             "private"
                     *           ]
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["TestSet"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listTests: {
        parameters: {
            query?: {
                skill?: "listening" | "reading" | "writing" | "speaking";
                question_type?: string;
                topic?: string;
                done?: boolean;
                /** @description The client shows "Other" for an unknown value. */
                source?: string;
                /** @description The client shows "Other" for an unknown value. */
                trust?: string;
                /** @description Words to look for in the title. */
                q?: string;
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description The `next_cursor` of the previous page. */
                cursor?: components["parameters"]["Cursor"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of tests. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "title": "Test 1",
                     *           "source": "user_import",
                     *           "trust": "unverified",
                     *           "skills": [
                     *             "listening",
                     *             "reading"
                     *           ],
                     *           "labels": [
                     *             "private"
                     *           ]
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["TestPage"];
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
    getTest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the test. A record the caller may not see answers 404. */
                test_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The test. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "title": "Test 1",
                     *       "source": "user_import",
                     *       "trust": "unverified",
                     *       "labels": [
                     *         "private"
                     *       ],
                     *       "visibility": "private",
                     *       "sections": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000003",
                     *           "skill": "listening",
                     *           "complete": true,
                     *           "exam_allowed": true,
                     *           "reasons": []
                     *         },
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000004",
                     *           "skill": "reading",
                     *           "complete": false,
                     *           "exam_allowed": false,
                     *           "reasons": [
                     *             "MISSING_ANSWERS"
                     *           ]
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["TestDetail"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The test was withdrawn. */
            410: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "This test was withdrawn.",
                     *       "status": 410,
                     *       "code": "WITHDRAWN",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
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
    deleteTest: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                test_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The test is in the trash. */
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
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    updateTest: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                test_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "title": "Cambridge 17, Test 1",
                 *       "labels": {
                 *         "topic": "education",
                 *         "parts": [
                 *           {
                 *             "part": 1,
                 *             "accent": "british"
                 *           }
                 *         ],
                 *         "groups": [
                 *           {
                 *             "first_question": 1,
                 *             "question_type": "form_completion"
                 *           }
                 *         ]
                 *       }
                 *     }
                 */
                "application/json": components["schemas"]["UpdateTestRequest"];
            };
        };
        responses: {
            /** @description The test after the change. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "title": "Cambridge 17, Test 1",
                     *       "source": "user_upload",
                     *       "trust": "unverified",
                     *       "labels": [
                     *         "private"
                     *       ],
                     *       "visibility": "private",
                     *       "topic": {
                     *         "value": "education",
                     *         "source": "user"
                     *       },
                     *       "classification": "done",
                     *       "sections": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000003",
                     *           "skill": "listening",
                     *           "complete": true,
                     *           "exam_allowed": true,
                     *           "reasons": [],
                     *           "parts": [
                     *             {
                     *               "part": 1,
                     *               "context": {
                     *                 "value": "social_dialogue",
                     *                 "source": "ai"
                     *               },
                     *               "accent": {
                     *                 "value": "british",
                     *                 "source": "user"
                     *               }
                     *             }
                     *           ],
                     *           "groups": [
                     *             {
                     *               "position": 1,
                     *               "part": 1,
                     *               "first_question": 1,
                     *               "last_question": 10,
                     *               "question_type": {
                     *                 "value": "form_completion",
                     *                 "source": "user"
                     *               }
                     *             }
                     *           ]
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["TestDetail"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The test was withdrawn. */
            410: {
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
    listTrashedTests: {
        parameters: {
            query?: {
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description The `next_cursor` of the previous page. */
                cursor?: components["parameters"]["Cursor"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of trashed tests. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "title": "Test 1",
                     *           "source": "user_upload",
                     *           "skills": [
                     *             "listening"
                     *           ],
                     *           "deleted_at": "2026-12-16T08:00:00Z",
                     *           "purge_at": "2027-01-15T08:00:00Z"
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["TrashedTestPage"];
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
    restoreTest: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                test_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The restored test. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "title": "Test 1",
                     *       "source": "user_upload",
                     *       "trust": "unverified",
                     *       "skills": [
                     *         "listening"
                     *       ],
                     *       "labels": [
                     *         "private"
                     *       ],
                     *       "topic": null,
                     *       "classification": "none"
                     *     }
                     */
                    "application/json": components["schemas"]["TestSummary"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The number of the test in its book was taken (code NUMBER_TAKEN). */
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
    getVersionMaterial: {
        parameters: {
            query: {
                purpose: "classify";
                skill: "listening";
                job_id: string;
            };
            header?: never;
            path: {
                version_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The material. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "version_id": "0192f2a0-0000-7000-8000-000000000005",
                     *       "skill": "listening",
                     *       "title": null,
                     *       "user_labels": {
                     *         "topic": null
                     *       },
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "user_labels": {
                     *             "context": null,
                     *             "accent": null
                     *           },
                     *           "sentences": [
                     *             {
                     *               "index": 0,
                     *               "text": "Good morning, Lakeside Library."
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "groups": [
                     *         {
                     *           "group": 1,
                     *           "part": 1,
                     *           "first_number": 1,
                     *           "last_number": 5,
                     *           "instruction": "Complete the form below.",
                     *           "user_label": null,
                     *           "samples": [
                     *             "Surname: ____"
                     *           ]
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["VersionMaterial"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    createAiSection: {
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
                 *       "user_id": "0192f2a0-0000-7000-8000-000000000001",
                 *       "job_id": "0192f2a0-0000-7000-8000-0000000000a1",
                 *       "lesson": {
                 *         "origin": "ai_composed",
                 *         "level": 1,
                 *         "part": 1,
                 *         "context": "social_dialogue",
                 *         "accent": "british",
                 *         "topic": "education",
                 *         "title": "Library card",
                 *         "speakers": [
                 *           {
                 *             "id": "A",
                 *             "role": "librarian"
                 *           },
                 *           {
                 *             "id": "B",
                 *             "role": "new resident"
                 *           }
                 *         ],
                 *         "sentences": [
                 *           {
                 *             "index": 0,
                 *             "speaker": "A",
                 *             "text": "What is your surname?"
                 *           },
                 *           {
                 *             "index": 1,
                 *             "speaker": "B",
                 *             "text": "It is Brown."
                 *           }
                 *         ],
                 *         "groups": [
                 *           {
                 *             "type": "form_completion",
                 *             "instruction": "Complete the form. Write ONE WORD for each answer.",
                 *             "word_limit": 1,
                 *             "questions": [
                 *               {
                 *                 "number": 1,
                 *                 "prompt": "Surname: ____",
                 *                 "answer": "Brown",
                 *                 "accepted": [],
                 *                 "evidence": [
                 *                   1
                 *                 ]
                 *               }
                 *             ]
                 *           }
                 *         ]
                 *       }
                 *     }
                 */
                "application/json": components["schemas"]["CreateAiSectionRequest"];
            };
        };
        responses: {
            /** @description The lesson was stored before. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "test_id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "section_id": "0192f2a0-0000-7000-8000-000000000003",
                     *       "version_id": "0192f2a0-0000-7000-8000-000000000005"
                     *     }
                     */
                    "application/json": components["schemas"]["AiSectionCreated"];
                };
            };
            /** @description The lesson is stored. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "test_id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "section_id": "0192f2a0-0000-7000-8000-000000000003",
                     *       "version_id": "0192f2a0-0000-7000-8000-000000000005"
                     *     }
                     */
                    "application/json": components["schemas"]["AiSectionCreated"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getSectionCandidates: {
        parameters: {
            query: {
                user_id: string;
                skill: "listening";
                level: number;
                limit?: number;
                audio?: "ready";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The candidates. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "test_id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "section_id": "0192f2a0-0000-7000-8000-000000000003",
                     *           "version_id": "0192f2a0-0000-7000-8000-000000000005",
                     *           "title": "Getting a library card",
                     *           "source": "ai_made",
                     *           "level": 1,
                     *           "topic": "society_community",
                     *           "context": "social_dialogue",
                     *           "accent": "american",
                     *           "audio": "missing",
                     *           "created_at": "2026-12-16T08:00:00Z"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SectionCandidates"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    createMediaLinks: {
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
                 *       "items": [
                 *         {
                 *           "type": "audio",
                 *           "id": "0192f2a0-0000-7000-8000-000000000001"
                 *         },
                 *         {
                 *           "type": "page",
                 *           "id": "0192f2a0-0000-7000-8000-000000000002"
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": {
                    items: {
                        /** @enum {string} */
                        type: "page" | "audio";
                        /** Format: uuid */
                        id: string;
                    }[];
                };
            };
        };
        responses: {
            /** @description One link per item, in the same order. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "url": "https://files.example.test/a/1",
                     *           "expires_at": "2026-11-26T08:00:00Z"
                     *         },
                     *         {
                     *           "url": "https://files.example.test/p/2",
                     *           "expires_at": "2026-11-26T08:00:00Z"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": {
                        items: {
                            /** Format: uri */
                            url: string;
                            /** Format: date-time */
                            expires_at: string;
                        }[];
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    createSnapshot: {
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
                 *       "section_id": "0192f2a0-0000-7000-8000-000000000001",
                 *       "user_id": "0192f2a0-0000-7000-8000-000000000009"
                 *     }
                 */
                "application/json": {
                    /** Format: uuid */
                    section_id: string;
                    /**
                     * Format: uuid
                     * @description The learner the attempt is for. The section must belong to a test this user may read.
                     */
                    user_id: string;
                };
            };
        };
        responses: {
            /** @description The snapshot. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "version_id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "test_id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "section_id": "0192f2a0-0000-7000-8000-000000000003",
                     *       "skill": "listening",
                     *       "source_kind": "user_upload",
                     *       "trust": "unverified",
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "title": "Part 1",
                     *           "topic": "travel"
                     *         }
                     *       ],
                     *       "audio": [
                     *         {
                     *           "part": 1,
                     *           "media_id": "0192f2a0-0000-7000-8000-000000000001",
                     *           "duration_ms": 615000,
                     *           "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                     *           "segments": [
                     *             {
                     *               "kind": "audio",
                     *               "source_start_ms": 0,
                     *               "source_end_ms": 600000,
                     *               "play_start_ms": 0,
                     *               "duration_ms": 600000
                     *             },
                     *             {
                     *               "kind": "silence",
                     *               "play_start_ms": 600000,
                     *               "duration_ms": 15000
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "questions": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-000000000001",
                     *           "number": 12,
                     *           "part": 2,
                     *           "question_type": "note_completion",
                     *           "prompt": "The tour starts near the ____",
                     *           "word_limit": {
                     *             "words": 2,
                     *             "numbers": 1
                     *           }
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Snapshot"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The test was withdrawn (code TEST_WITHDRAWN). */
            410: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "Test withdrawn",
                     *       "status": 410,
                     *       "code": "TEST_WITHDRAWN",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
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
    getVersionAnswers: {
        parameters: {
            query: {
                /** @description The user the answers are for. */
                user_id: string;
            };
            header?: never;
            path: {
                /** @description Id of a test version. */
                version_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The effective answers. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "version_id": "0192f2a0-0000-7000-8000-000000000001",
                     *       "items": [
                     *         {
                     *           "question_id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "number": 12,
                     *           "accepted": [
                     *             "library",
                     *             "the library"
                     *           ],
                     *           "source": "original",
                     *           "rule": "exact_case_insensitive",
                     *           "evidence": {
                     *             "text": "The City Library is open to everyone.",
                     *             "start_ms": 184200,
                     *             "end_ms": 188900
                     *           }
                     *         },
                     *         {
                     *           "question_id": "0192f2a0-0000-7000-8000-000000000003",
                     *           "number": 13,
                     *           "accepted": [
                     *             "north",
                     *             "south"
                     *           ],
                     *           "group": {
                     *             "id": "0192f2a0-0000-7000-8000-000000000001",
                     *             "questions": [
                     *               13,
                     *               14
                     *             ],
                     *             "accepted_set": [
                     *               "north",
                     *               "south"
                     *             ],
                     *             "order": "any"
                     *           },
                     *           "source": "user",
                     *           "rule": "exact_case_insensitive"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["VersionAnswers"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getSectionTranscriptForLearning: {
        parameters: {
            query: {
                /** @description The learner who asks. */
                user_id: string;
                /** @description Whether to make audio links. */
                audio?: boolean;
            };
            header?: never;
            path: {
                section_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The transcript. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *       "version_id": "0192f2a0-0000-7000-8000-000000000001",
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
                     *           ]
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["SectionTranscript"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            /** @description The section is not the user's (NOT_FOUND) or has no transcript with marks (NO_TRANSCRIPT). */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The test was withdrawn (code WITHDRAWN). */
            410: {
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
    getListeningParts: {
        parameters: {
            query: {
                user_id: string;
                part: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The parts. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "test_id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "section_id": "0192f2a0-0000-7000-8000-000000000003",
                     *           "version_id": "0192f2a0-0000-7000-8000-000000000005",
                     *           "source": "own",
                     *           "level": null,
                     *           "has_transcript": true,
                     *           "done": false,
                     *           "created_at": "2026-12-16T08:00:00Z",
                     *           "number": 1
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["ListeningParts"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getKeywordSource: {
        parameters: {
            query: {
                user_id: string;
                part: number;
            };
            header?: never;
            path: {
                section_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The sentences. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "section_id": "0192f2a0-0000-7000-8000-000000000003",
                     *       "version_id": "0192f2a0-0000-7000-8000-000000000005",
                     *       "sentences": [
                     *         {
                     *           "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0401",
                     *           "text": "The deposit is paid at the front desk."
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["KeywordSource"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    searchTranscriptClips: {
        parameters: {
            query: {
                /** @description The learner who asks, as the caller verified it. */
                user_id: string;
                /** @description A word or a phrase of at most 5 words, with at least one letter. The length is counted after trimming. */
                word: string;
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The pieces found. Nothing found is an empty list. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "test_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0201",
                     *           "test_title": "Museum visit",
                     *           "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *           "version_id": "0192f2a0-0000-7000-8000-000000000001",
                     *           "sentence_id": "0192e1b4-2a6d-8c80-8f44-6b7a9c0d0401",
                     *           "part": 1,
                     *           "text": "The curator opened the new gallery.",
                     *           "accent": "british",
                     *           "audio": {
                     *             "url": "https://media.example.test/audio/part1.mp3?sig=abc",
                     *             "expires_at": "2026-12-16T13:00:00Z"
                     *           },
                     *           "start_ms": 12400,
                     *           "end_ms": 15100
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["TranscriptClipList"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getImportMaterial: {
        parameters: {
            query: {
                purpose: "answer_suggest";
                skill: "listening";
                /** @description The job of ai-media that reads. */
                job_id: string;
                /** @description Comma separated question numbers (1 to 40) to keep; all when empty. */
                only_numbers?: string;
            };
            header?: never;
            path: {
                import_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The material. */
            200: {
                headers: {
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "draft_revision": 4,
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "sentences": [
                     *             {
                     *               "id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0401",
                     *               "text": "The library opens at nine on weekdays."
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "questions": [
                     *         {
                     *           "number": 3,
                     *           "part": 1,
                     *           "group": 1,
                     *           "type": "short_answer",
                     *           "prompt": "The library opens at ____ on weekdays.",
                     *           "question_hash": "2c0780a4dd7bb3a4c32ecb09fb5f72b7f440d2d9cc48de675bb7fa1523a61ae3",
                     *           "options": []
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["ImportMaterial"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            422: components["responses"]["Unprocessable"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getSectionTranscriptForEdit: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                section_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The transcript to correct. */
            200: {
                headers: {
                    /** @description The `revision`. Send it back as If-Match when correcting. */
                    ETag?: string;
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *       "revision": 3,
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "source": "stt",
                     *           "sentences": [
                     *             {
                     *               "seq": 0,
                     *               "text": "Good morning, this is the city library.",
                     *               "source": "stt",
                     *               "start_ms": 1200,
                     *               "end_ms": 4100,
                     *               "words": [
                     *                 {
                     *                   "text": "Good",
                     *                   "start_ms": 1200,
                     *                   "end_ms": 1500,
                     *                   "low_confidence": false
                     *                 },
                     *                 {
                     *                   "text": "morning,",
                     *                   "start_ms": 1500,
                     *                   "end_ms": 2000,
                     *                   "low_confidence": true
                     *                 }
                     *               ]
                     *             }
                     *           ]
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["EditableTranscript"];
                };
            };
            401: components["responses"]["Unauthorized"];
            /** @description The section is not the caller's (NOT_FOUND) or has no transcript (NO_TRANSCRIPT). */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "This section has no transcript.",
                     *       "status": 404,
                     *       "code": "NO_TRANSCRIPT",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    editSectionTranscript: {
        parameters: {
            query?: never;
            header: {
                /** @description The `revision` (the ETag) of the transcript as last read. */
                "If-Match": string;
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                section_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "ops": [
                 *         {
                 *           "op": "edit_sentence",
                 *           "part": 1,
                 *           "seq": 0,
                 *           "text": "Good morning, this is the City Library."
                 *         },
                 *         {
                 *           "op": "confirm_sentence",
                 *           "part": 1,
                 *           "seq": 1
                 *         }
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["EditTranscriptRequest"];
            };
        };
        responses: {
            /** @description The transcript after the correction. */
            200: {
                headers: {
                    /** @description The new `revision`. */
                    ETag?: string;
                    /** @description Always `no-store`. */
                    "Cache-Control"?: "no-store";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "section_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0301",
                     *       "revision": 4,
                     *       "parts": [
                     *         {
                     *           "part": 1,
                     *           "source": "user",
                     *           "sentences": [
                     *             {
                     *               "seq": 0,
                     *               "text": "Good morning, this is the City Library.",
                     *               "source": "user",
                     *               "start_ms": 1200,
                     *               "end_ms": 4100,
                     *               "words": [
                     *                 {
                     *                   "text": "Good",
                     *                   "start_ms": 1200,
                     *                   "end_ms": 1500,
                     *                   "low_confidence": false
                     *                 }
                     *               ]
                     *             }
                     *           ]
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["EditableTranscript"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The transcript changed since it was read. */
            412: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The transcript changed; read it again.",
                     *       "status": 412,
                     *       "code": "PRECONDITION_FAILED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description An op is not valid (field `ops[i].seq` code OUT_OF_RANGE, `ops[i].text` code EMPTY, TOO_LONG, TOO_LARGE or INVALID, `ops[i].start_ms` and `ops[i].end_ms` code OUT_OF_RANGE, `ops[i].part` code NOT_EMBEDDED, `ops` code TOO_MANY). */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The sentence does not exist.",
                     *       "status": 422,
                     *       "code": "VALIDATION_FAILED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000",
                     *       "errors": [
                     *         {
                     *           "field": "ops[0].seq",
                     *           "code": "OUT_OF_RANGE"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    putAnswerOverride: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                question_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "accepted": [
                 *         "library",
                 *         "the library"
                 *       ],
                 *       "note": "The speaker says \"library\"."
                 *     }
                 */
                "application/json": components["schemas"]["AnswerOverrideRequest"];
            };
        };
        responses: {
            /** @description The correction was saved. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "correction_id": "0192f2a0-0000-7000-8000-0000000000c1",
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["AnswerCorrection"];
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
    deleteAnswerOverride: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                question_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The correction was removed. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "correction_id": "0192f2a0-0000-7000-8000-0000000000c1",
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["AnswerCorrection"];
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
    getAnswerHistory: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                question_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The history. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "source": "user",
                     *           "accepted": [
                     *             "library"
                     *           ],
                     *           "note": "The speaker says \"library\".",
                     *           "created_at": "2026-12-15T09:30:00Z",
                     *           "mine": true
                     *         },
                     *         {
                     *           "source": "original",
                     *           "accepted": [
                     *             "libary"
                     *           ],
                     *           "created_at": "2026-12-01T09:30:00Z",
                     *           "superseded_at": "2026-12-15T09:30:00Z",
                     *           "mine": false
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["AnswerHistory"];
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
    createContentReport: {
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
                 *       "target": {
                 *         "type": "question",
                 *         "id": "0192f2a0-0000-7000-8000-000000000009"
                 *       },
                 *       "reason": "wrong_answer",
                 *       "detail": "The speaker says library.",
                 *       "suggested_accepted": [
                 *         "library"
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["ContentReportRequest"];
            };
        };
        responses: {
            /** @description This report is already open. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "report_id": "0192f2a0-0000-7000-8000-0000000000d1"
                     *     }
                     */
                    "application/json": components["schemas"]["ContentReportCreated"];
                };
            };
            /** @description The report was recorded. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "report_id": "0192f2a0-0000-7000-8000-0000000000d1"
                     *     }
                     */
                    "application/json": components["schemas"]["ContentReportCreated"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            404: components["responses"]["NotFound"];
            /** @description The caller's own test is not shared (code NOT_SHARED). */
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
    listReviewQueue: {
        parameters: {
            query?: {
                kind?: "contribution" | "report";
                /** @description Page size. */
                limit?: components["parameters"]["Limit"];
                /** @description The `next_cursor` of the previous page. */
                cursor?: components["parameters"]["Cursor"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of the queue. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "id": "0192f2a0-0000-7000-8000-0000000000e1",
                     *           "kind": "report",
                     *           "priority": 1,
                     *           "test_id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "test_title": "Test 1",
                     *           "target_type": "test",
                     *           "target_id": "0192f2a0-0000-7000-8000-000000000002",
                     *           "report_count": 2,
                     *           "reasons": [
                     *             "copyright"
                     *           ],
                     *           "claimed_until": null,
                     *           "claimed_by_me": false,
                     *           "claimed_by_other": false,
                     *           "created_at": "2026-12-24T08:00:00Z"
                     *         }
                     *       ],
                     *       "next_cursor": null,
                     *       "has_more": false
                     *     }
                     */
                    "application/json": components["schemas"]["ReviewQueuePage"];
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
    getReviewItem: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the review item. */
                item_id: components["parameters"]["ReviewItemId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The item. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0192f2a0-0000-7000-8000-0000000000e1",
                     *       "kind": "contribution",
                     *       "priority": 3,
                     *       "test_id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "test_title": "Test 1",
                     *       "target_type": "test",
                     *       "target_id": "0192f2a0-0000-7000-8000-000000000002",
                     *       "report_count": 0,
                     *       "reasons": [],
                     *       "claimed_until": null,
                     *       "claimed_by_me": false,
                     *       "claimed_by_other": false,
                     *       "created_at": "2026-12-24T08:00:00Z",
                     *       "reports": [],
                     *       "sections": [
                     *         {
                     *           "section_id": "0192f2a0-0000-7000-8000-000000000003",
                     *           "skill": "listening",
                     *           "version_id": "0192f2a0-0000-7000-8000-000000000004",
                     *           "preview": {
                     *             "skill": "listening",
                     *             "revision": 1,
                     *             "parts": [],
                     *             "questions": [],
                     *             "warnings": []
                     *           }
                     *         }
                     *       ],
                     *       "media": [
                     *         {
                     *           "kind": "audio",
                     *           "label": "part-1",
                     *           "url": "http://127.0.0.1:19091/learn-ielts-uploads/uploads/a?signature=x",
                     *           "expires_at": "2026-12-24T12:00:00Z"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["ReviewItemDetail"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    claimReviewItem: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the review item. */
                item_id: components["parameters"]["ReviewItemId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The claim. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "claimed_until": "2026-12-24T08:15:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["ReviewClaim"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The item is taken or closed. */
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
    decideReviewItem: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the review item. */
                item_id: components["parameters"]["ReviewItemId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "decision": "return",
                 *       "reason": "The answer key does not match the audio.",
                 *       "seen_version_ids": [
                 *         "0192f2a0-0000-7000-8000-000000000004"
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["ReviewDecisionRequest"];
            };
        };
        responses: {
            /** @description The decision was recorded. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "item_id": "0192f2a0-0000-7000-8000-0000000000e1",
                     *       "state": "returned"
                     *     }
                     */
                    "application/json": components["schemas"]["ReviewDecisionResult"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            404: components["responses"]["NotFound"];
            /** @description The item cannot be decided now. */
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
    takeDownTest: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the test. */
                test_id: components["parameters"]["AdminTestId"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "reason": "A rights holder complained."
                 *     }
                 */
                "application/json": components["schemas"]["TakedownRequest"];
            };
        };
        responses: {
            /** @description The test is withdrawn. */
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
            422: components["responses"]["Unprocessable"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    reinstateTest: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                /** @description Id of the test. */
                test_id: components["parameters"]["AdminTestId"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The test is not withdrawn. */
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
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listContentAudit: {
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
