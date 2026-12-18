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
        get: operations["identityHealth"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/auth/otp": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ask for a six-digit sign-in code by email.
         * @description The 202 is identical whether or not the email has an account (F10-R03); a stranger's email gets the
         *     same answer and no account is made.
         */
        post: operations["requestOtp"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/auth/otp/verify": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Exchange the code for a session.
         * @description Errors OTP_INVALID (422), OTP_EXPIRED (410) and OTP_LOCKED (429) are fixed codes.
         */
        post: operations["verifyOtp"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/auth/refresh": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Renew the access cookie with the refresh cookie.
         * @description A second tab that refreshes within 10 seconds of the first gets the same result and is not treated
         *     as theft. A refresh value used again after that revokes the whole session (REFRESH_REUSED).
         */
        post: operations["refreshSession"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/auth/logout": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** End the current session. */
        post: operations["logout"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/me": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The signed-in user. */
        get: operations["getMe"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Change the display name, time zone or language.
         * @description Only the sent fields change. If-Match is optional; the last write per field wins without it.
         */
        patch: operations["updateMe"];
        trace?: never;
    };
    "/api/v1/me/devices": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Devices signed in to the account. */
        get: operations["listMyDevices"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/me/devices/{device_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /**
         * Sign a device out remotely.
         * @description That device cannot refresh any more; the other devices keep working (F13-R01). A device that is
         *     not the caller's answers 404, never 403.
         */
        delete: operations["revokeMyDevice"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/jwks": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Public keys that verify access tokens. */
        get: operations["getJwks"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/internal/v1/sessions/revoked": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Sessions revoked in the last minutes, so the gateway can reject their tokens. */
        get: operations["listRecentlyRevokedSessions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/me/profile": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The study profile (onboarding answers).
         * @description F10-R01. A value the learner never gave is null, or the default with its name in `defaults_used`.
         */
        get: operations["getProfile"];
        /**
         * Replace the study profile.
         * @description F10-R01, F10-R04. Every answer can be skipped. PUT replaces: an absent or null field is not set. `If-Match` is optional; the last write wins without it.
         */
        put: operations["saveProfile"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/me/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The settings of every feature.
         * @description F10-R08, F10-R11, F10-R13. The app language is `locale` of `getMe`.
         */
        get: operations["getSettings"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Change some settings.
         * @description F10-R08. Only the sent fields change. If-Match is optional; the last write per field wins without it.
         */
        patch: operations["updateSettings"];
        trace?: never;
    };
    "/internal/v1/users/{user_id}/profile": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Profile and settings of a user, for another service.
         * @description Used when a service has no copy yet or the profile just changed. An unknown user is 404.
         */
        get: operations["getUserProfile"];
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
        DeviceInfo: {
            name: string;
            /** @description One of web, desktop, ios, android. The client shows "Other" for an unknown value. */
            platform: string;
            app_version: string;
        };
        Device: {
            /** Format: uuid */
            id: string;
            name: string;
            platform: string;
            app_version: string;
            /** Format: date-time */
            last_used_at: string;
            /** Format: date-time */
            created_at: string;
            current: boolean;
        };
        Me: {
            /** Format: uuid */
            id: string;
            /** Format: email */
            email: string;
            display_name: string | null;
            roles: ("learner" | "moderator" | "admin")[];
            groups: string[];
            /** @description IANA time zone name. */
            tz: string;
            /** @enum {string} */
            locale: "vi" | "en";
        };
        Session: {
            /** Format: uuid */
            session_id: string;
            /** Format: uuid */
            device_id: string;
            /** Format: date-time */
            access_expires_at: string;
            user: components["schemas"]["Me"];
        };
        Jwk: {
            kty: string;
            kid: string;
            use: string;
            alg: string;
        } & {
            [key: string]: unknown;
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
        /** @description Declared bands; null is not given. */
        BandSet: {
            overall: number | null;
            listening: number | null;
            reading: number | null;
            writing: number | null;
            speaking: number | null;
        };
        BandSetInput: {
            overall?: number | null;
            listening?: number | null;
            reading?: number | null;
            writing?: number | null;
            speaking?: number | null;
        };
        Profile: {
            current_band: components["schemas"]["BandSet"];
            target_band: components["schemas"]["BandSet"];
            /** Format: date */
            exam_date: string | null;
            /** @enum {string|null} */
            weakest_skill: "listening" | "reading" | "writing" | "speaking" | null;
            /** @description Default 20 already applied. */
            minutes_per_day: number;
            /** @description Default already applied. */
            days_per_week: number;
            onboarding_done: boolean;
            /** @description Names of the fields the learner did not choose. */
            defaults_used: string[];
        };
        /** @description PUT replaces the profile; an absent or null field is not set. */
        ProfileInput: {
            current_band?: components["schemas"]["BandSetInput"] | null;
            target_band?: components["schemas"]["BandSetInput"] | null;
            /** Format: date */
            exam_date?: string | null;
            /** @enum {string|null} */
            weakest_skill?: "listening" | "reading" | "writing" | "speaking" | null;
            minutes_per_day?: number | null;
            days_per_week?: number | null;
            onboarding_done?: boolean | null;
        };
        Settings: {
            /**
             * @description Language of explanations. Server default `vi`.
             * @enum {string}
             */
            explain_lang: "vi" | "en" | "both";
            /** @description Local time `HH:MM`. Server default null (no reminder). */
            reminder_time: string | null;
            /**
             * @description Server default `system`.
             * @enum {string}
             */
            theme: "light" | "dark" | "system";
            /**
             * @description Percent. Server default 100.
             * @enum {integer}
             */
            font_scale: 90 | 100 | 115 | 130;
            /** @description Keyboard shortcuts. Server default true. */
            shortcuts: boolean;
            /** @description Wrong questions to diagnose. Server default 5. */
            diagnose_limit: number;
            /** @description Server default 2. */
            transcript_after_replays: number;
            /**
             * @description Server default `auto`.
             * @enum {string}
             */
            dictation_level: "auto" | "words" | "half" | "full";
            /**
             * Format: uuid
             * @description AI voice. Server default null.
             */
            voice_id: string | null;
        };
        SettingsInput: {
            /** @enum {string} */
            explain_lang?: "vi" | "en" | "both";
            reminder_time?: string | null;
            /** @enum {string} */
            theme?: "light" | "dark" | "system";
            /** @enum {integer} */
            font_scale?: 90 | 100 | 115 | 130;
            shortcuts?: boolean;
            diagnose_limit?: number;
            transcript_after_replays?: number;
            /** @enum {string} */
            dictation_level?: "auto" | "words" | "half" | "full";
            /** Format: uuid */
            voice_id?: string | null;
        };
        UserProfile: {
            /** Format: uuid */
            user_id: string;
            version: number;
            /** @description IANA time zone name. */
            tz: string;
            /** @enum {string} */
            locale: "vi" | "en";
            profile: components["schemas"]["Profile"];
            settings: components["schemas"]["Settings"];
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
    identityHealth: {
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
    requestOtp: {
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
                "application/json": {
                    /** Format: email */
                    email: string;
                    /** @enum {string} */
                    locale: "vi" | "en";
                };
            };
        };
        responses: {
            /** @description A code was sent if the address can sign in. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": {
                        /** Format: uuid */
                        challenge_id: string;
                        /**
                         * @description Seconds the code stays valid.
                         * @example 600
                         */
                        expires_in: number;
                        /**
                         * @description Seconds before another code may be asked.
                         * @example 60
                         */
                        resend_after: number;
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            422: components["responses"]["Unprocessable"];
            /** @description Too many codes asked. */
            429: {
                headers: {
                    /** @description Seconds to wait before trying again. */
                    "Retry-After"?: number;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "Too many codes asked.",
                     *       "status": 429,
                     *       "code": "OTP_RATE_LIMITED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    verifyOtp: {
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
                "application/json": {
                    /** Format: uuid */
                    challenge_id: string;
                    code: string;
                    device: components["schemas"]["DeviceInfo"];
                };
            };
        };
        responses: {
            /** @description Signed in; tokens are only in Set-Cookie. */
            200: {
                headers: {
                    /**
                     * @description Two cookies, each HttpOnly, Secure, SameSite=Lax. Access cookie `ielts_at` (Path=/) and
                     *     refresh cookie `ielts_rt` (Path=/api/v1/auth). The body carries no token.
                     */
                    "Set-Cookie"?: string;
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Session"];
                };
            };
            400: components["responses"]["BadRequest"];
            /** @description The code has expired. */
            410: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The code has expired.",
                     *       "status": 410,
                     *       "code": "OTP_EXPIRED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The code is wrong. */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The code is wrong.",
                     *       "status": 422,
                     *       "code": "OTP_INVALID",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Too many wrong codes; the challenge is locked. */
            429: {
                headers: {
                    /** @description Seconds to wait before trying again. */
                    "Retry-After"?: number;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "Too many wrong codes; the challenge is locked.",
                     *       "status": 429,
                     *       "code": "OTP_LOCKED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    refreshSession: {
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
            /** @description Signed in; tokens are only in Set-Cookie. */
            200: {
                headers: {
                    /**
                     * @description Two cookies, each HttpOnly, Secure, SameSite=Lax. Access cookie `ielts_at` (Path=/) and
                     *     refresh cookie `ielts_rt` (Path=/api/v1/auth). The body carries no token.
                     */
                    "Set-Cookie"?: string;
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Session"];
                };
            };
            400: components["responses"]["BadRequest"];
            /** @description The refresh value was used before; the session is revoked. */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The refresh value was used before; the session is revoked.",
                     *       "status": 401,
                     *       "code": "REFRESH_REUSED",
                     *       "trace_id": "0192f3c0-0000-7000-8000-000000000000"
                     *     }
                     */
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            403: components["responses"]["Forbidden"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    logout: {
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
            /** @description Signed out; the cookies are cleared. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getMe: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The user. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Me"];
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    updateMe: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
                "If-Match"?: string;
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": {
                    display_name?: string;
                    /** @description IANA time zone name. */
                    tz?: string;
                    /** @enum {string} */
                    locale?: "vi" | "en";
                };
            };
        };
        responses: {
            /** @description The updated user. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Me"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            /** @description The user changed since the ETag. */
            412: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The user changed since the ETag.",
                     *       "status": 412,
                     *       "code": "PRECONDITION_FAILED",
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
    listMyDevices: {
        parameters: {
            query?: {
                limit?: number;
                cursor?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One page of devices. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": {
                        items: components["schemas"]["Device"][];
                        next_cursor: string | null;
                        has_more: boolean;
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    revokeMyDevice: {
        parameters: {
            query?: never;
            header: {
                /** @description UUIDv7 chosen by the caller. Sending the same write again with the same key counts once. */
                "Idempotency-Key": components["parameters"]["IdempotencyKey"];
                /** @description Fixed value that the web app sends on every write; the gateway rejects a write without it. */
                "X-Requested-With": components["parameters"]["WebRequest"];
            };
            path: {
                device_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The device is signed out. */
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
    getJwks: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A JWK set. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": {
                        keys: components["schemas"]["Jwk"][];
                    };
                };
            };
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    listRecentlyRevokedSessions: {
        parameters: {
            query?: {
                since_minutes?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Revoked sessions. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": {
                        items: {
                            /** Format: uuid */
                            session_id: string;
                            /** Format: uuid */
                            user_id: string;
                            /** Format: uuid */
                            device_id: string;
                            /** Format: date-time */
                            revoked_at: string;
                        }[];
                    };
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    getProfile: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The profile. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "current_band": {
                     *         "overall": null,
                     *         "listening": 5.5,
                     *         "reading": null,
                     *         "writing": null,
                     *         "speaking": null
                     *       },
                     *       "target_band": {
                     *         "overall": 6.5,
                     *         "listening": null,
                     *         "reading": null,
                     *         "writing": null,
                     *         "speaking": null
                     *       },
                     *       "exam_date": "2027-03-20",
                     *       "weakest_skill": "listening",
                     *       "minutes_per_day": 30,
                     *       "days_per_week": 5,
                     *       "onboarding_done": true,
                     *       "defaults_used": []
                     *     }
                     */
                    "application/json": components["schemas"]["Profile"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    saveProfile: {
        parameters: {
            query?: never;
            header: {
                "If-Match"?: string;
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
                "application/json": components["schemas"]["ProfileInput"];
            };
        };
        responses: {
            /** @description The profile. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Profile"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            /** @description The profile changed since the ETag. */
            412: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The profile changed since the ETag.",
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
    getSettings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The settings. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settings"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            429: components["responses"]["TooManyRequests"];
            500: components["responses"]["InternalError"];
            503: components["responses"]["ServiceUnavailable"];
        };
    };
    updateSettings: {
        parameters: {
            query?: never;
            header: {
                "If-Match"?: string;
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
                "application/json": components["schemas"]["SettingsInput"];
            };
        };
        responses: {
            /** @description The settings. */
            200: {
                headers: {
                    ETag?: string;
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settings"];
                };
            };
            400: components["responses"]["BadRequest"];
            401: components["responses"]["Unauthorized"];
            403: components["responses"]["Forbidden"];
            /** @description The settings changed since the ETag. */
            412: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "type": "about:blank",
                     *       "title": "The settings changed since the ETag.",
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
    getUserProfile: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The user. */
                user_id: string;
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
                    "application/json": components["schemas"]["UserProfile"];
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
}
