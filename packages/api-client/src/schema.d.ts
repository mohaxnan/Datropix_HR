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
    "/v1/access/permissions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Every permission code the API checks (the rows of the roles matrix).
         * @description Permission: `platform.role.read`.
         */
        get: operations["listPermissions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/access/roles": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The company's roles with the permission codes each grants.
         * @description Permission: `platform.role.read`.
         */
        get: operations["listRoles"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/access/users": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The company's users (memberships) with their roles, oldest first.
         * @description Permission: `platform.user.read`. Ids, status and roles only; names and e-mail addresses come
         *     from the identity endpoints (T-0096).
         */
        get: operations["listUsers"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/access/users/{membership_id}/roles": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Give a user a role with a data scope.
         * @description Permission: `platform.role.assign` (scope ALL). The caller must hold every permission of the
         *     role under a scope covering the requested one, and only an owner (scope ALL) assigns `owner`;
         *     otherwise 403. 404 when the membership is not one of the company's; 400 names invalid fields
         *     (`role_code` UNKNOWN_ROLE, `legal_entity_id` REQUIRED / NOT_ALLOWED / UNKNOWN, `scope`
         *     NOT_AVAILABLE for ORG_UNIT, `scope` OWNER_REQUIRES_ALL when `owner` is given any scope but
         *     ALL); 409 CONFLICT `role_code` ALREADY_ASSIGNED. Audited
         *     (`access.role_assignment.create`) with a security alert (`security_alert.role_assignment.create`).
         */
        post: operations["assignRole"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/access/users/{membership_id}/roles/{role_code}": {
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
         * Remove a role from a user.
         * @description Same permission and rules as assigning. 404 when the user does not hold the role; 409
         *     CONFLICT `role_code` LAST_OWNER when it is the company's last active owner (scope ALL). Audited
         *     (`access.role_assignment.delete`) with a security alert (`security_alert.role_assignment.delete`).
         */
        delete: operations["unassignRole"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/audit/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The audit log, newest first, with optional filters.
         * @description Permission: `platform.audit.read`. Filters combine with AND. `from` is inclusive, `to`
         *     exclusive (400 `to` MUST_BE_AFTER_FROM otherwise). Security alerts (spec §9) are events whose
         *     `action` starts with `security_alert.`.
         */
        get: operations["listAuditEvents"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/auth/callback": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Finish the round trip and issue the session.
         * @description Needs the pre-session cookie, `X-CSRF-Token` = `LoginStartResponse.csrf_token` and `Origin` =
         *     the web origin (else 403). Every refusal (unknown, used or expired state, another browser's
         *     state, a token that fails a check, an unknown or inactive account, no access to the company) is
         *     the same 401 UNAUTHENTICATED. `REDIRECT` (at most once per sign-in): the company needs MFA and
         *     the login did not have it, or the Keycloak login was too old for the company's absolute session
         *     limit; send the browser to `authorize_url` again. A brokered (SSO) login is refused until SSO
         *     exists (ADR-0016). Audited (`identity.session.create`).
         */
        post: operations["completeLogin"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/auth/login": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Start a round trip to Keycloak (sign-in, step-up to MFA, or re-authentication).
         * @description No session needed for `LOGIN`; `STEP_UP` and `REAUTH` need one (else 401). Needs `Origin` = the
         *     web origin (else 403). Stores a single-use login state (10 minutes) bound to the pre-session
         *     cookie, which this response sets. Send the browser to `authorize_url`; Keycloak returns it to the
         *     web callback route with `code` and `state`, which the web app POSTs to `/v1/auth/callback`.
         *     `REAUTH`, and `LOGIN` without a live session, always ask Keycloak for the credentials again
         *     (`prompt=login`, `max_age=0`). Every call issues a new pre-session cookie. Rate limited per
         *     source together with `/v1/auth/callback` (429 RATE_LIMITED). Answers are `Cache-Control: no-store`.
         */
        post: operations["startLogin"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/auth/logout": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Sign out.
         * @description Needs its CSRF token and `Origin` when the browser still holds a session cookie. Ends the
         *     session and clears its cookie; the Keycloak session is ended server-side when possible,
         *     otherwise the next sign-in from this browser asks for the credentials again. Audited
         *     (`identity.session.revoke`, written together with the revoke). A session that had already
         *     ended (idle, expired, revoked) also gets 204: the cookie is cleared and the next sign-in asks
         *     for credentials. The web app then shows its own signed-out page (never Keycloak's logout page).
         */
        post: operations["logout"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/auth/session": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The current session.
         * @description 401 when the request has no live session. Each request extends the idle timeout.
         */
        get: operations["getSession"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/auth/switch": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Switch to another of the user's companies (a new session; the old one ends).
         * @description Needs a session, its CSRF token and `Origin`. 404 when the company is not one of the user's
         *     active memberships. `REDIRECT`: that company needs MFA and this session has not got it; the
         *     response sets the pre-session cookie, and the callback POST names the company in `tenant_id`.
         *     Audited (`identity.session.switch`) in the target company.
         */
        post: operations["switchCompany"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/documents/expiring": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listExpiringDocuments"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listEmployees"];
        put?: never;
        post: operations["createEmployee"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEmployee"];
        put: operations["updateEmployee"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/contracts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listContracts"];
        put?: never;
        post: operations["createContract"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/contracts/{contract_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateContract"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/deactivate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["deactivateEmployee"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/documents": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listIdentityDocuments"];
        put?: never;
        post: operations["createIdentityDocument"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/documents/{document_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateIdentityDocument"];
        post?: never;
        delete: operations["deleteIdentityDocument"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listEmploymentEvents"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/org-units": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listOrgUnits"];
        put?: never;
        post: operations["createOrgUnit"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/org-units/{org_unit_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getOrgUnit"];
        put: operations["updateOrgUnit"];
        post?: never;
        delete: operations["deleteOrgUnit"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/positions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listPositions"];
        put?: never;
        post: operations["createPosition"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/positions/{position_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getPosition"];
        put: operations["updatePosition"];
        post?: never;
        delete: operations["deletePosition"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tenancy/company-profile": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The company profile (display names).
         * @description Permission: `platform.company.read`.
         */
        get: operations["getCompanyProfile"];
        /**
         * Replace the company display names.
         * @description Permission: `platform.company.update`. Names are trimmed; each must be 1–200 characters
         *     (400 with `details` naming `display_name_ar` / `display_name_en`). Audited
         *     (`tenancy.company_profile.update`) when a name changes.
         */
        put: operations["updateCompanyProfile"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tenancy/feature-flags": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The company's feature flags with their effective values (read-only).
         * @description Permission: `platform.settings.read`. A flag not listed is off.
         */
        get: operations["listFeatureFlags"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tenancy/legal-entities": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The company's legal entities, oldest first.
         * @description Permission: `platform.company.read`.
         */
        get: operations["listLegalEntities"];
        put?: never;
        /**
         * Add a legal entity.
         * @description Permission: `platform.company.update`. 400 names every invalid field; 409 CONFLICT with
         *     `details` = [{field: unified_number, code: DUPLICATE}] when the company already has an entity
         *     with this unified number. Audited (`tenancy.legal_entity.create`).
         */
        post: operations["createLegalEntity"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tenancy/legal-entities/{legal_entity_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * One legal entity.
         * @description Permission: `platform.company.read`. 404 when it is not one of the company's entities.
         */
        get: operations["getLegalEntity"];
        /**
         * Replace every writable field of a legal entity.
         * @description Permission: `platform.company.update`. Same rules as create; 404 when it is not one of the
         *     company's entities. Legal entities are never deleted: set `status` to `INACTIVE`. Audited
         *     (`tenancy.legal_entity.update`, changed fields only) when something changes.
         */
        put: operations["updateLegalEntity"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tenancy/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Every company setting (spec §7) with its default.
         * @description Permission: `platform.settings.read`.
         */
        get: operations["getCompanySettings"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Change some settings, all or none.
         * @description Permission: `platform.settings.update`. Each change names a `key` from `getCompanySettings`;
         *     `value: null` (or no `value`) restores the default. Field errors point at `changes[i].key`
         *     (UNKNOWN_SETTING, DUPLICATE) or `changes[i].value` (INVALID_VALUE, OUT_OF_RANGE, DUPLICATE,
         *     INCONSISTENT for rules across keys: idle timeout ≤ absolute session length; the week start is
         *     not a weekend day). Allowed values per key:
         *     `general.timezone` IANA zone id (default `Asia/Riyadh`) · `general.currency` `SAR` ·
         *     `general.default_language` `ar` | `en` · `display.calendar` `HIJRI_FIRST` | `GREGORIAN_FIRST` |
         *     `BOTH` · `display.digits` `WESTERN` | `ARABIC_INDIC` · `work.week_start` ISO weekday 1 (Monday)–7
         *     (Sunday, default) · `work.weekend_days` 0–6 distinct ISO weekdays (default [5, 6]) ·
         *     `work.weekly_hours` 1–48 · `security.session_idle_minutes` 5–60 (default 30) ·
         *     `security.session_absolute_minutes` 60–1440 (default 720) · `security.mfa_policy` `ADMINS` |
         *     `ALL_USERS` (OWNER and HR_ADMIN always need MFA) · `security.password_min_length` 12–128.
         *     Audited: one event per key whose value changes — `security_alert.setting.update` for
         *     `security.*` keys (a security alert), `tenancy.setting.update` for the others.
         */
        patch: operations["updateCompanySettings"];
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        /**
         * @description USER = a signed-in user · SYSTEM = a background job · PLATFORM = a platform administrator.
         * @enum {string}
         */
        ActorKind: "USER" | "SYSTEM" | "PLATFORM";
        AuditEventPage: {
            items: components["schemas"]["AuditEventView"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description One audit event. `before` / `after` hold only the changed fields; credential fields show
         *     `[REDACTED]` (before) and `[CHANGED]` (after), never a value.
         */
        AuditEventView: {
            /** @description `module.resource.verb`, e.g. `tenancy.setting.update`. */
            action: string;
            actor_kind: components["schemas"]["ActorKind"];
            /**
             * Format: uuid
             * @description The user for USER actors; null for SYSTEM and PLATFORM.
             */
            actor_user_id: string | null;
            /** @description Changed fields after the change. */
            after: Record<string, never> | null;
            /** @description Changed fields before the change (null for a creation). */
            before: Record<string, never> | null;
            /** Format: uuid */
            entity_id: string | null;
            /** @description e.g. `legal_entity`, `tenant_setting`. */
            entity_type: string;
            /** @description True when the event also holds encrypted personal values (not returned here). */
            has_encrypted_values: boolean;
            /** Format: uuid */
            id: string;
            /** @description Client IP address of the request, if known. */
            ip: string | null;
            occurred_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            request_id: string | null;
        };
        AuthResult: {
            authorize_url: string | null;
            csrf_token: string | null;
            result: components["schemas"]["AuthResultKind"];
            session: components["schemas"]["SessionView"] | null;
        };
        /** @enum {string} */
        AuthResultKind: "SIGNED_IN" | "REDIRECT";
        /**
         * @description Which calendar the source document used.
         * @enum {string}
         */
        CalendarSource: "GREGORIAN" | "HIJRI";
        CallbackRequest: {
            /** @description The `code` query parameter Keycloak returned to the web callback route. */
            code: string;
            /** @description The `state` query parameter Keycloak returned. */
            state: string;
            /**
             * Format: uuid
             * @description The company to enter (must be one of the user's). Omitted: the server chooses.
             */
            tenant_id?: string | null;
        };
        /**
         * Format: date
         * @description Gregorian calendar date, YYYY-MM-DD, no time or zone.
         * @example 2027-03-01
         */
        CivilDate: string;
        /** @description The company's display names. A name is null until it is first set. */
        CompanyProfile: {
            display_name_ar: string | null;
            display_name_en: string | null;
        };
        CompanyProfileUpdate: {
            /** @description 1–200 characters after trimming. */
            display_name_ar: string;
            /** @description 1–200 characters after trimming. */
            display_name_en: string;
        };
        CompanySettingsResponse: {
            settings: components["schemas"]["SettingView"][];
        };
        CompanySettingsUpdate: {
            changes: components["schemas"]["SettingChange"][];
        };
        /** @description A contract. */
        Contract: {
            basic_salary: components["schemas"]["Money"];
            contract_type: components["schemas"]["ContractType"];
            created_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            employee_id: string;
            end_date: components["schemas"]["CivilDate"] | null;
            housing_allowance: components["schemas"]["Money"];
            /** Format: uuid */
            id: string;
            other_allowances: components["schemas"]["Money"];
            probation_end_date: components["schemas"]["CivilDate"] | null;
            start_date: components["schemas"]["CivilDate"];
            /** @description basic + housing + other. */
            total_salary: components["schemas"]["Money"];
            updated_at: components["schemas"]["Timestamp"];
            /** Format: int32 */
            weekly_hours: number;
        };
        /** @description The writable fields of a contract (create and full replace). */
        ContractInput: {
            /** @description Monthly basic salary in halalas, ≥ 0. */
            basic_salary: components["schemas"]["Money"];
            contract_type: components["schemas"]["ContractType"];
            end_date?: components["schemas"]["CivilDate"] | null;
            /** @description Monthly housing allowance in halalas, ≥ 0. */
            housing_allowance: components["schemas"]["Money"];
            /** @description Other monthly allowances in halalas, ≥ 0. */
            other_allowances: components["schemas"]["Money"];
            probation_end_date?: components["schemas"]["CivilDate"] | null;
            start_date: components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description 1–72.
             */
            weekly_hours: number;
        };
        /** @description An employee's contracts, newest start first. */
        ContractList: {
            items: components["schemas"]["Contract"][];
        };
        /** @enum {string} */
        ContractType: "FIXED" | "INDEFINITE";
        /** @description Body of deactivate. */
        DeactivateInput: {
            /** @description Last working day (not before the hire date). */
            end_date: components["schemas"]["CivilDate"];
            /** @description Optional reason, 1–200 characters (kept in the employment history). */
            reason?: string | null;
        };
        /** @enum {string} */
        DocumentType: "NATIONAL_ID" | "IQAMA" | "PASSPORT" | "BORDER_NUMBER" | "WORK_PERMIT" | "DRIVING_LICENSE" | "HEALTH_CERTIFICATE" | "OTHER";
        /** @description An employee with every field (identity numbers and IBAN decrypted for the reader). */
        Employee: {
            birth_date: components["schemas"]["RecordedDate"] | null;
            created_at: components["schemas"]["Timestamp"];
            employee_code: string;
            end_date: components["schemas"]["CivilDate"] | null;
            family_name_ar: string;
            family_name_en: string;
            first_name_ar: string;
            first_name_en: string;
            /** @description First + second + third + family name (Arabic). */
            full_name_ar: string;
            full_name_en: string;
            gender: components["schemas"]["Gender"];
            hire_date: components["schemas"]["CivilDate"];
            iban: string | null;
            /** Format: uuid */
            id: string;
            iqama_number: string | null;
            /** Format: uuid */
            legal_entity_id: string;
            /** Format: uuid */
            manager_id: string | null;
            mobile: string | null;
            national_id: string | null;
            nationality: string;
            /** Format: uuid */
            org_unit_id: string | null;
            passport_number: string | null;
            /** Format: uuid */
            position_id: string | null;
            second_name_ar: string | null;
            second_name_en: string | null;
            status: components["schemas"]["EmployeeStatus"];
            third_name_ar: string | null;
            third_name_en: string | null;
            updated_at: components["schemas"]["Timestamp"];
        };
        /**
         * @description The writable fields of an employee (create and full replace). Status changes only through
         *     deactivate. Optional fields may be omitted or null; an empty string is invalid.
         */
        EmployeeInput: {
            birth_date?: components["schemas"]["RecordedDate"] | null;
            /** @description Display code, unique within the company: letters, digits, `_`, `-` (1–30). */
            employee_code: string;
            /** @description 1–100 characters. */
            family_name_ar: string;
            /** @description 1–100 characters. */
            family_name_en: string;
            /** @description 1–100 characters. */
            first_name_ar: string;
            /** @description 1–100 characters. */
            first_name_en: string;
            gender: components["schemas"]["Gender"];
            hire_date: components["schemas"]["CivilDate"];
            /** @description Saudi IBAN `SA` + 22 digits (spaces allowed on input). Stored encrypted. */
            iban?: string | null;
            /** @description Iqama number: 10 digits starting with 2. Unique within the company. Stored encrypted. */
            iqama_number?: string | null;
            /**
             * Format: uuid
             * @description The ONE legal entity that employs the person.
             */
            legal_entity_id: string;
            /**
             * Format: uuid
             * @description The direct manager (another employee of the company).
             */
            manager_id?: string | null;
            /** @description 8–15 digits, optional leading `+`. */
            mobile?: string | null;
            /** @description Saudi national ID: 10 digits starting with 1. Unique within the company. Stored encrypted. */
            national_id?: string | null;
            /** @description ISO 3166-1 alpha-3 code, e.g. `SAU`. */
            nationality: string;
            /** Format: uuid */
            org_unit_id?: string | null;
            /** @description Passport number, 5–20 letters/digits (stored upper case, encrypted). */
            passport_number?: string | null;
            /** Format: uuid */
            position_id?: string | null;
            second_name_ar?: string | null;
            second_name_en?: string | null;
            third_name_ar?: string | null;
            third_name_en?: string | null;
        };
        /** @description A page of employees, by employee code. */
        EmployeePage: {
            items: components["schemas"]["EmployeeSummary"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @enum {string} */
        EmployeeStatus: "ACTIVE" | "INACTIVE";
        /** @description An employee as listed (no identity numbers, no IBAN), with display names of unit and position. */
        EmployeeSummary: {
            employee_code: string;
            end_date: components["schemas"]["CivilDate"] | null;
            full_name_ar: string;
            full_name_en: string;
            gender: components["schemas"]["Gender"];
            hire_date: components["schemas"]["CivilDate"];
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            legal_entity_id: string;
            /** Format: uuid */
            manager_id: string | null;
            nationality: string;
            /** Format: uuid */
            org_unit_id: string | null;
            org_unit_name_ar: string | null;
            org_unit_name_en: string | null;
            /** Format: uuid */
            position_id: string | null;
            position_title_ar: string | null;
            position_title_en: string | null;
            status: components["schemas"]["EmployeeStatus"];
        };
        /** @description One entry of an employee's employment history. */
        EmploymentEvent: {
            changes: components["schemas"]["FieldChange"][];
            created_at: components["schemas"]["Timestamp"];
            effective_date: components["schemas"]["CivilDate"];
            /** Format: uuid */
            employee_id: string;
            event_type: components["schemas"]["EmploymentEventType"];
            /** Format: uuid */
            id: string;
        };
        /** @description An employee's history, newest first. */
        EmploymentEventList: {
            items: components["schemas"]["EmploymentEvent"][];
        };
        /** @enum {string} */
        EmploymentEventType: "HIRE" | "TRANSFER" | "POSITION_CHANGE" | "MANAGER_CHANGE" | "SALARY_CHANGE" | "CONTRACT_CHANGE" | "TERMINATION";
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
        /** @description A document in the expiry list (no number). */
        ExpiringDocument: {
            /**
             * Format: int32
             * @description Days from today (Asia/Riyadh) to the expiry date; negative = already expired.
             */
            days_left: number;
            /** Format: uuid */
            document_id: string;
            document_type: components["schemas"]["DocumentType"];
            employee_code: string;
            employee_full_name_ar: string;
            employee_full_name_en: string;
            /** Format: uuid */
            employee_id: string;
            expiry_date: components["schemas"]["RecordedDate"];
        };
        /** @description A page of the expiry list, soonest first. */
        ExpiringDocumentPage: {
            items: components["schemas"]["ExpiringDocument"][];
            page: components["schemas"]["PageInfo"];
        };
        FeatureFlagsResponse: {
            flags: components["schemas"]["FeatureFlagView"][];
        };
        FeatureFlagView: {
            enabled: boolean;
            key: string;
            source: components["schemas"]["FlagSource"];
        };
        /** @description One changed field of an event. Values are display strings (ids, dates, halalas). */
        FieldChange: {
            after: string | null;
            before: string | null;
            field: string;
        };
        /** @description One field-level problem. `field` is a schema field path (never a client-chosen key or value); `code` is UPPER_SNAKE. */
        FieldError: {
            code: string;
            field: string;
        };
        /**
         * @description DEFAULT = no stored value (the default in code) · PLAN = from the subscription plan · TENANT = company override.
         * @enum {string}
         */
        FlagSource: "DEFAULT" | "PLAN" | "TENANT";
        /** @enum {string} */
        Gender: "MALE" | "FEMALE";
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
        /** @description An identity document (number decrypted for the reader). */
        IdentityDocument: {
            created_at: components["schemas"]["Timestamp"];
            document_type: components["schemas"]["DocumentType"];
            /** Format: uuid */
            employee_id: string;
            expiry_date: components["schemas"]["RecordedDate"] | null;
            /** Format: uuid */
            id: string;
            issue_date: components["schemas"]["RecordedDate"] | null;
            issue_place: string | null;
            number: string;
            updated_at: components["schemas"]["Timestamp"];
        };
        /** @description The writable fields of an identity document (create and full replace). */
        IdentityDocumentInput: {
            document_type: components["schemas"]["DocumentType"];
            expiry_date?: components["schemas"]["RecordedDate"] | null;
            issue_date?: components["schemas"]["RecordedDate"] | null;
            /** @description 1–100 characters. */
            issue_place?: string | null;
            /** @description 1–30 letters, digits or `-` (stored upper case, encrypted). */
            number: string;
        };
        /** @description An employee's documents, by expiry (soonest first, no expiry last). */
        IdentityDocumentList: {
            items: components["schemas"]["IdentityDocument"][];
        };
        /** @description A legal entity (establishment) of the company. */
        LegalEntity: {
            address_additional_no: string | null;
            address_building_no: string | null;
            address_city: string | null;
            address_district: string | null;
            address_postal_code: string | null;
            address_short: string | null;
            address_street: string | null;
            cr_confirmed_on: null | components["schemas"]["CivilDate"];
            cr_number: string | null;
            created_at: components["schemas"]["Timestamp"];
            gosi_registration_no: string | null;
            /** Format: uuid */
            id: string;
            /** @description Display form `<office>-<sequence>` (read-only). */
            mhrsd_establishment_no: string | null;
            mhrsd_office_code: string | null;
            mhrsd_sequence: string | null;
            muqeem_establishment_no: string | null;
            name_ar: string;
            name_en: string;
            payroll_bank_sarie_id: string | null;
            /** @description Last 4 characters of the payroll IBAN (read-only; the IBAN itself is never returned). */
            payroll_iban_last4: string | null;
            status: components["schemas"]["LegalEntityStatus"];
            unified_number: string | null;
            updated_at: components["schemas"]["Timestamp"];
        };
        /**
         * @description The writable fields of a legal entity (government fields #1–7 + national address). Optional
         *     identifiers may be omitted or null; an empty string is invalid. The payroll IBAN is not
         *     writable yet (field encryption comes with the secrets module).
         */
        LegalEntityInput: {
            address_additional_no?: string | null;
            address_building_no?: string | null;
            /** @description 1–100 characters. */
            address_city?: string | null;
            /** @description 1–200 characters. */
            address_district?: string | null;
            address_postal_code?: string | null;
            address_short?: string | null;
            /** @description 1–200 characters. */
            address_street?: string | null;
            /** @description Date of the latest annual CR confirmation. */
            cr_confirmed_on?: null | components["schemas"]["CivilDate"];
            /** @description Commercial registration number (legacy). */
            cr_number?: string | null;
            gosi_registration_no?: string | null;
            /** @description MHRSD labor office code. Given together with mhrsd_sequence (else 400 mhrsd_sequence BOTH_OR_NONE). */
            mhrsd_office_code?: string | null;
            mhrsd_sequence?: string | null;
            muqeem_establishment_no?: string | null;
            /** @description 1–200 characters after trimming. */
            name_ar: string;
            /** @description 1–200 characters after trimming. */
            name_en: string;
            payroll_bank_sarie_id?: string | null;
            status: components["schemas"]["LegalEntityStatus"];
            /** @description Unified National Number (700). Unique within the company. */
            unified_number?: string | null;
        };
        LegalEntityPage: {
            items: components["schemas"]["LegalEntity"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description INACTIVE replaces deletion (employees and payroll reference legal entities).
         * @enum {string}
         */
        LegalEntityStatus: "ACTIVE" | "INACTIVE";
        /**
         * @description Why the browser starts a round trip to Keycloak.
         * @enum {string}
         */
        LoginPurpose: "LOGIN" | "STEP_UP" | "REAUTH";
        LoginRequest: {
            purpose: components["schemas"]["LoginPurpose"];
        };
        LoginStartResponse: {
            /** @description Send the browser here (Keycloak). Never build or change it. */
            authorize_url: string;
            /** @description Send it as `X-CSRF-Token` with the callback POST. */
            csrf_token: string;
        };
        /** @description One user of the company. */
        Member: {
            created_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            membership_id: string;
            /** @description Roles held, sorted by role code. */
            roles: components["schemas"]["RoleAssignment"][];
            status: components["schemas"]["MembershipStatus"];
            /** Format: uuid */
            user_id: string;
        };
        MemberPage: {
            items: components["schemas"]["Member"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description Status of a membership in this company.
         * @enum {string}
         */
        MembershipStatus: "ACTIVE" | "SUSPENDED";
        /** @description One company the user may enter. */
        MembershipView: {
            /** @description True when entering this company needs MFA (LoA 2) for this user. */
            mfa_required: boolean;
            /** @description The user's roles there (role codes). */
            role_codes: string[];
            /** Format: uuid */
            tenant_id: string;
            tenant_name_ar: string;
            tenant_name_en: string;
        };
        /**
         * Format: int64
         * @description Amount in halalas (1 SAR = 100 halalas), signed 64-bit integer. Never a decimal.
         * @example 150050
         */
        Money: number;
        /** @description An org unit. */
        OrgUnit: {
            /**
             * Format: int64
             * @description Employees directly in this unit (ACTIVE only).
             */
            active_employee_count: number;
            code: string | null;
            created_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
            /** Format: uuid */
            parent_id: string | null;
            updated_at: components["schemas"]["Timestamp"];
        };
        /** @description The writable fields of an org unit (create and full replace). */
        OrgUnitInput: {
            /** @description Optional short code, unique within the company: letters, digits, `_`, `-` (1–30). */
            code?: string | null;
            /** @description 1–200 characters. */
            name_ar: string;
            /** @description 1–200 characters. */
            name_en: string;
            /**
             * Format: uuid
             * @description The parent unit; null for a top-level unit. A unit cannot be its own ancestor.
             */
            parent_id?: string | null;
        };
        /** @description Every org unit of the company (flat; build the tree from `parent_id`). */
        OrgUnitList: {
            items: components["schemas"]["OrgUnit"][];
        };
        /** @description The `page` object of every list response. */
        PageInfo: {
            /** @description True if another page exists after this one. */
            has_more: boolean;
            /** @description Pass as `cursor` to get the next page. Null exactly when has_more is false. */
            next_cursor: string | null;
        };
        PermissionListResponse: {
            /** @description Sorted by code. */
            permissions: components["schemas"]["PermissionView"][];
        };
        /** @description One entry of the permission catalog. */
        PermissionView: {
            /** @description `module.resource.action`. */
            code: string;
            /** @description English description; the UI shows a translated label by code. */
            description: string;
            module: string;
        };
        /** @description A position. */
        Position: {
            /**
             * Format: int64
             * @description Employees holding this position (ACTIVE only).
             */
            active_employee_count: number;
            created_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            id: string;
            ssco_code: string | null;
            title_ar: string;
            title_en: string;
            updated_at: components["schemas"]["Timestamp"];
        };
        /** @description The writable fields of a position (create and full replace). */
        PositionInput: {
            /** @description Saudi Standard Classification of Occupations code, 4–10 digits. */
            ssco_code?: string | null;
            /** @description 1–200 characters. */
            title_ar: string;
            /** @description 1–200 characters. */
            title_en: string;
        };
        /** @description Every position of the company, by English title. */
        PositionList: {
            items: components["schemas"]["Position"][];
        };
        /** @description A civil date from a document. The Gregorian value always; the Hijri value as written when calendar_source is HIJRI, null otherwise. */
        RecordedDate: {
            calendar_source: components["schemas"]["CalendarSource"];
            gregorian: components["schemas"]["CivilDate"];
            hijri: null | components["schemas"]["HijriDate"];
        };
        /** @description One role held by a membership. */
        RoleAssignment: {
            created_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            legal_entity_id: string | null;
            /** Format: uuid */
            membership_id: string;
            /** Format: uuid */
            org_unit_id: string | null;
            role_code: string;
            scope: components["schemas"]["ScopeKind"];
        };
        RoleAssignmentInput: {
            /**
             * Format: uuid
             * @description Required when `scope` is LEGAL_ENTITY, otherwise omitted or null.
             */
            legal_entity_id?: string | null;
            /**
             * Format: uuid
             * @description Required when `scope` is ORG_UNIT, otherwise omitted or null.
             */
            org_unit_id?: string | null;
            /** @description Code of one of the company's roles. */
            role_code: string;
            scope: components["schemas"]["ScopeKind"];
        };
        RoleListResponse: {
            /** @description Default roles first (owner, hr_admin, hr_officer, manager, employee), then others by code. */
            roles: components["schemas"]["RoleView"][];
        };
        /** @description A role of the company with the permission codes it grants. */
        RoleView: {
            /** @description Stable code, e.g. `owner`, `hr_admin`. */
            code: string;
            /** Format: uuid */
            id: string;
            /** @description A default role (cannot be deleted or renamed). */
            is_system: boolean;
            name_ar: string;
            name_en: string;
            /** @description Sorted permission codes. */
            permissions: string[];
        };
        /**
         * @description The data a role assignment applies to: ALL = the whole company · LEGAL_ENTITY = one legal
         *     entity and its people · ORG_UNIT = one org unit and the units below · TEAM = the holder's
         *     reports (manager chain) · SELF = the holder's own data.
         * @enum {string}
         */
        ScopeKind: "ALL" | "LEGAL_ENTITY" | "ORG_UNIT" | "TEAM" | "SELF";
        /** @description The signed-in session as the SPA sees it. */
        SessionView: {
            /** @description Send it as `X-CSRF-Token` on every state-changing request. Changes with the session. */
            csrf_token: string;
            /** @description Absolute end of the session (counted from the Keycloak `auth_time`). */
            expires_at: components["schemas"]["Timestamp"];
            /** @description End of the session if no request arrives before then (extended by every request). */
            idle_expires_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            membership_id: string;
            /** @description Every company the user may switch to (this one included). */
            memberships: components["schemas"]["MembershipView"][];
            /**
             * Format: uuid
             * @description The ONE company this session acts for.
             */
            tenant_id: string;
            /** Format: uuid */
            user_id: string;
        };
        SettingChange: {
            key: string;
            /** @description The new value; null or absent restores the default. */
            value?: unknown;
        };
        /**
         * @description Screen group of a setting.
         * @enum {string}
         */
        SettingGroup: "GENERAL" | "DATES" | "WORK_DAYS" | "SECURITY";
        /** @description One company setting. `value` and `default_value` have the JSON shape named by `value_type`. */
        SettingView: {
            default_value: unknown;
            group: components["schemas"]["SettingGroup"];
            /** @description True when no value is stored (the default applies). */
            is_default: boolean;
            /** @description Stable key, e.g. `general.timezone`. */
            key: string;
            /** @description The effective value (the stored one, or the default). */
            value: unknown;
            value_type: components["schemas"]["ValueType"];
        };
        SwitchRequest: {
            /**
             * Format: uuid
             * @description The company to switch to (one of the user's memberships).
             */
            tenant_id: string;
        };
        /**
         * Format: date-time
         * @description Instant in UTC, RFC 3339 with milliseconds and Z.
         * @example 2026-12-07T09:00:00.000Z
         */
        Timestamp: string;
        /**
         * @description JSON shape of a setting value (STRING_LIST / INTEGER_LIST are arrays).
         * @enum {string}
         */
        ValueType: "STRING" | "INTEGER" | "BOOLEAN" | "STRING_LIST" | "INTEGER_LIST";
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
    listPermissions: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The permission catalog. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PermissionListResponse"];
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
    listRoles: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The company's roles with their permissions. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RoleListResponse"];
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
    listUsers: {
        parameters: {
            query?: {
                /** @description The previous page's `page.next_cursor`; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of the company's users (memberships) with their roles, oldest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MemberPage"];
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
    assignRole: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                membership_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RoleAssignmentInput"];
            };
        };
        responses: {
            /** @description The new role assignment. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RoleAssignment"];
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
    unassignRole: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                membership_id: string;
                role_code: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The role was removed. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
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
    listAuditEvents: {
        parameters: {
            query?: {
                /** @description Only this action, e.g. `tenancy.setting.update`. */
                action?: string;
                /** @description Only events of this user. */
                actor_user_id?: string;
                /** @description The previous page's `page.next_cursor`; omit for the first page. */
                cursor?: string;
                /** @description Only events about this record. */
                entity_id?: string;
                /** @description Only events about this kind of record, e.g. `legal_entity`. */
                entity_type?: string;
                /** @description Events at or after this instant. */
                from?: components["schemas"]["Timestamp"];
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Events before this instant. */
                to?: components["schemas"]["Timestamp"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of audit events, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AuditEventPage"];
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
    completeLogin: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CallbackRequest"];
            };
        };
        responses: {
            /** @description Signed in (session cookie set) or continue at Keycloak. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AuthResult"];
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
    startLogin: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LoginRequest"];
            };
        };
        responses: {
            /** @description Where to send the browser, plus the pre-session CSRF token. Sets the pre-session cookie. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoginStartResponse"];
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
    logout: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Signed out: the session is ended and its cookie cleared. Also 204 when the session had already ended (idle, expired, revoked): the cookie is cleared and the next sign-in from this browser asks for credentials. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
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
    getSession: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The current session (401 when there is none). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SessionView"];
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
    switchCompany: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SwitchRequest"];
            };
        };
        responses: {
            /** @description A new session in that company (the old one is ended), or a step-up to MFA first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AuthResult"];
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
    listExpiringDocuments: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /**
                 * @description Documents expiring within this many days from today (1–365, default 60); already expired
                 *     documents are always included.
                 */
                within_days?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Documents of active employees expiring soon or expired, soonest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExpiringDocumentPage"];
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
    listEmployees: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Only employees of this legal entity. */
                legal_entity_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Only employees of this org unit or any unit below it. */
                org_unit_id?: string;
                /**
                 * @description Part of a name (Arabic or English) or of the employee code, 1–100 characters. A 10-digit
                 *     national ID or iqama number matches that employee exactly.
                 */
                q?: string;
                /** @description Only employees with this status. */
                status?: "ACTIVE" | "INACTIVE";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of employees, by employee code. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeePage"];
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
    createEmployee: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmployeeInput"];
            };
        };
        responses: {
            /** @description The created employee. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Employee"];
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
    getEmployee: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The employee. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Employee"];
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
    updateEmployee: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmployeeInput"];
            };
        };
        responses: {
            /** @description The updated employee. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Employee"];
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
    listContracts: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The employee's contracts, newest start first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ContractList"];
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
    createContract: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ContractInput"];
            };
        };
        responses: {
            /** @description The created contract. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Contract"];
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
    updateContract: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                contract_id: string;
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ContractInput"];
            };
        };
        responses: {
            /** @description The updated contract. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Contract"];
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
    deactivateEmployee: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DeactivateInput"];
            };
        };
        responses: {
            /** @description The deactivated employee. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Employee"];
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
    listIdentityDocuments: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The employee's identity documents, soonest expiry first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["IdentityDocumentList"];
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
    createIdentityDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["IdentityDocumentInput"];
            };
        };
        responses: {
            /** @description The created identity document. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["IdentityDocument"];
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
    updateIdentityDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                document_id: string;
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["IdentityDocumentInput"];
            };
        };
        responses: {
            /** @description The updated identity document. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["IdentityDocument"];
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
    deleteIdentityDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                document_id: string;
                employee_id: string;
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
    listEmploymentEvents: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The employment history, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmploymentEventList"];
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
    listOrgUnits: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every org unit (flat; build the tree from parent_id). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgUnitList"];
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
    createOrgUnit: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["OrgUnitInput"];
            };
        };
        responses: {
            /** @description The created org unit. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgUnit"];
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
    getOrgUnit: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                org_unit_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The org unit. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgUnit"];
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
    updateOrgUnit: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                org_unit_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["OrgUnitInput"];
            };
        };
        responses: {
            /** @description The updated org unit. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgUnit"];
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
    deleteOrgUnit: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                org_unit_id: string;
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
    listPositions: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every position, by English title. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PositionList"];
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
    createPosition: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PositionInput"];
            };
        };
        responses: {
            /** @description The created position. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Position"];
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
    getPosition: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                position_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The position. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Position"];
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
    updatePosition: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                position_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PositionInput"];
            };
        };
        responses: {
            /** @description The updated position. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Position"];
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
    deletePosition: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                position_id: string;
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
    getCompanyProfile: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The company profile. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CompanyProfile"];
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
    updateCompanyProfile: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CompanyProfileUpdate"];
            };
        };
        responses: {
            /** @description The updated company profile. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CompanyProfile"];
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
    listFeatureFlags: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The tenant's feature flags. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FeatureFlagsResponse"];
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
    listLegalEntities: {
        parameters: {
            query?: {
                /** @description The previous page's `page.next_cursor`; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of legal entities, oldest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LegalEntityPage"];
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
    createLegalEntity: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LegalEntityInput"];
            };
        };
        responses: {
            /** @description The created legal entity. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LegalEntity"];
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
    getLegalEntity: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The legal entity. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LegalEntity"];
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
    updateLegalEntity: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LegalEntityInput"];
            };
        };
        responses: {
            /** @description The updated legal entity. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LegalEntity"];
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
    getCompanySettings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every company setting with its default. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CompanySettingsResponse"];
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
    updateCompanySettings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CompanySettingsUpdate"];
            };
        };
        responses: {
            /** @description Every company setting after the change. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CompanySettingsResponse"];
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
