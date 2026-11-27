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
         * @description Only the service that created the job can read it; another service gets `404`. A job that has not succeeded answers `409 NOT_READY`. A result is never overwritten: a new result is a new `result_version`.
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
        /**
         * @description Kinds accepted in slice 1; later slices add values.
         * @enum {string}
         */
        JobKind: "import.page_split" | "import.align" | "import.detect_tests" | "import.ocr" | "import.transcript" | "stt.words";
        /** @enum {string} */
        JobPriority: "now" | "minutes" | "night";
        /** @enum {string} */
        JobState: "queued" | "running" | "succeeded" | "failed" | "cancelled";
        /**
         * @description Why a job failed or was cancelled. A fixed list. FILE_CORRUPT: the file is not a PDF, cannot be read, or needs a password (permanent). FILE_INFECTED: the virus scan found something (permanent). FILE_TIMEOUT: the file work took too long (retryable). SANDBOX_UNAVAILABLE: the isolated file runner or the virus scanner cannot answer (retryable).
         * @enum {string}
         */
        JobCode: "PROVIDER_UNAVAILABLE" | "PROVIDER_RATE_LIMITED" | "PROVIDER_TIMEOUT" | "PROVIDER_REJECTED" | "PROVIDER_BAD_REPLY" | "INPUT_INVALID" | "INPUT_TOO_LARGE" | "STT_FAILED" | "STT_TIMEOUT" | "AUDIO_NOT_FOUND" | "CANCELLED" | "LEASE_EXPIRED" | "FILE_CORRUPT" | "FILE_INFECTED" | "FILE_TIMEOUT" | "SANDBOX_UNAVAILABLE" | "INTERNAL";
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
            /** @description The job has not succeeded yet (code NOT_READY). */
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
}
