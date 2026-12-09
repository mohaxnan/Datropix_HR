// GENERATED from contracts/openapi.yaml by contracts/tools (npm --prefix contracts/tools run generate).
// DO NOT EDIT BY HAND: change the contract, then regenerate.

export interface paths {
    "/health": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Health probe, including the database.
         * @description 200 when the server runs AND the database answers a trivial query within 2 seconds.
         *     503 SERVICE_UNAVAILABLE (standard error body, `details` = [{field: database, code: UNAVAILABLE}])
         *     when the database does not answer. Reads no tenant data and needs no authentication.
         *     `version` is the deployed build's git commit SHA (a deploy compares it with the SHA it shipped).
         */
        get: operations["getHealth"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/openapi.json": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The server's generated OpenAPI document (used for the contract drift check). */
        get: operations["getOpenApiDocument"];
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
         * @description Which calendar the source document used.
         * @enum {string}
         */
        CalendarSource: "GREGORIAN" | "HIJRI";
        /**
         * Format: date
         * @description Gregorian calendar date, YYYY-MM-DD, no time or zone.
         * @example 2027-03-01
         */
        CivilDate: string;
        ErrorBody: {
            /** @description Stable machine code; the UI translates it (ADR-0005 rule 8). */
            code: components["schemas"]["ErrorCode"];
            /** @description Field-level problems (validation errors); empty otherwise. */
            details: components["schemas"]["FieldError"][];
            /** @description Developer-facing English text. Never contains personal data or request input. */
            message: string;
            /** @description Same value as the x-request-id response header. Null only if the error was produced outside a request. */
            request_id: string | null;
        };
        /**
         * @description VALIDATION_FAILED 400 · UNAUTHENTICATED 401 · FORBIDDEN 403 · NOT_FOUND 404 ·
         *     METHOD_NOT_ALLOWED 405 · CONFLICT 409 · PAYLOAD_TOO_LARGE 413 · UNSUPPORTED_MEDIA_TYPE 415 ·
         *     RATE_LIMITED 429 · INTERNAL 500 · SERVICE_UNAVAILABLE 503
         * @enum {string}
         */
        ErrorCode: "VALIDATION_FAILED" | "UNAUTHENTICATED" | "FORBIDDEN" | "NOT_FOUND" | "METHOD_NOT_ALLOWED" | "CONFLICT" | "PAYLOAD_TOO_LARGE" | "UNSUPPORTED_MEDIA_TYPE" | "RATE_LIMITED" | "INTERNAL" | "SERVICE_UNAVAILABLE";
        /** @description The error response body for every non-2xx response. */
        ErrorResponse: {
            error: components["schemas"]["ErrorBody"];
        };
        /** @description One field-level problem. `field` is a schema field path (never a client-chosen key or value); `code` is UPPER_SNAKE. */
        FieldError: {
            code: string;
            field: string;
        };
        HealthResponse: {
            /** @description The database answered the health query (an unavailable database is a 503, not a value here). */
            database: components["schemas"]["HealthStatus"];
            status: components["schemas"]["HealthStatus"];
            /**
             * @description The build this server runs: the git commit SHA baked in at image build time (`APP_VERSION`),
             *     or `dev` for a local build. An identifier only, never free text.
             */
            version: string;
        };
        /** @enum {string} */
        HealthStatus: "OK";
        /**
         * @description Umm al-Qura Hijri date exactly as written on the source document, YYYY-MM-DD.
         * @example 1448-09-23
         */
        HijriDate: string;
        /**
         * Format: int64
         * @description Amount in halalas (1 SAR = 100 halalas), signed 64-bit integer. Never a decimal.
         * @example 150050
         */
        Money: number;
        /** @description The `page` object of every list response. */
        PageInfo: {
            /** @description True if another page exists after this one. */
            has_more: boolean;
            /** @description Pass as `cursor` to get the next page. Null exactly when has_more is false. */
            next_cursor: string | null;
        };
        /** @description A civil date from a document. The Gregorian value always; the Hijri value as written when calendar_source is HIJRI, null otherwise. */
        RecordedDate: {
            calendar_source: components["schemas"]["CalendarSource"];
            gregorian: components["schemas"]["CivilDate"];
            hijri: null | components["schemas"]["HijriDate"];
        };
        /**
         * Format: date-time
         * @description Instant in UTC, RFC 3339 with milliseconds and Z.
         * @example 2026-12-07T09:00:00.000Z
         */
        Timestamp: string;
    };
    responses: never;
    parameters: never;
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    getHealth: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The service and its database are up. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HealthResponse"];
                };
            };
            /** @description The database is unavailable (details name the failed check). */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorResponse"];
                };
            };
            /** @description Any error, in the standard error format. */
            default: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorResponse"];
                };
            };
        };
    };
    getOpenApiDocument: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The generated OpenAPI document. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": Record<string, never>;
                };
            };
            /** @description Any error, in the standard error format. */
            default: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorResponse"];
                };
            };
        };
    };
}
