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
         * @description Permission: `platform.role.read`. Each code carries its tree group, whether it takes a reach (`scoped`), whether it is sensitive, and the codes it needs.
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
    "/v1/access/permissions/{code}/holders": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Who holds one permission ("who can...?"), optionally only those whose reach covers an employee.
         * @description Permissions: `platform.role.read` + `platform.user.read` (scope ALL). Active users only, ordered by
         *     membership id; not paged (one row per user of the company at most). 404 for an unknown code; 404
         *     when `employee_id` is not an employee of the company. Ids and roles only, no personal data.
         */
        get: operations["listPermissionHolders"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/access/permissions/{code}/holders/export": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The holders list as a CSV file.
         * @description Same permissions, parameters and rows as listing the holders. Audited (`access.lookup.export`).
         */
        get: operations["exportPermissionHolders"];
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
        /**
         * Create a custom role - empty, as a copy of a role, or from a starter template.
         * @description Permission: `platform.role.manage` (scope ALL). The code is generated (`c_` + 8 characters). 400
         *     `name_ar` / `name_en` TAKEN (case-insensitive, per company), `copy_from_role_code` UNKNOWN_ROLE,
         *     `copy_from_role_code` NOT_ALLOWED together with `template`; copying `owner` is refused (400
         *     `copy_from_role_code` READ_ONLY). The copied grants follow the NOT_HELD rule of replacing grants
         *     (403 with one detail per code). Audited (`access.role.create`, after) with
         *     `security_alert.role.sensitive_grant` when it starts with a sensitive permission.
         */
        post: operations["createRole"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/access/roles/{role_code}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * One role with its grants, version and user count.
         * @description Permission: `platform.role.read`. 404 when the company has no such role.
         */
        get: operations["getRole"];
        put?: never;
        post?: never;
        /**
         * Delete a custom role that no user holds.
         * @description Permission: `platform.role.manage` (scope ALL). 400 `role_code` SYSTEM_ROLE for a default role; 409
         *     CONFLICT `role_code` ROLE_IN_USE while any user holds it. Audited (`access.role.delete`, before).
         */
        delete: operations["deleteRole"];
        options?: never;
        head?: never;
        /**
         * Rename a custom role or change a role's descriptions.
         * @description Permission: `platform.role.manage` (scope ALL). Names of a default role are read-only (400 `name_ar`
         *     / `name_en` SYSTEM_ROLE); 400 `name_ar` / `name_en` TAKEN when another role of the company has the
         *     name (case-insensitive). Audited (`access.role.update`, before/after).
         */
        patch: operations["updateRole"];
        trace?: never;
    };
    "/v1/access/roles/{role_code}/grants": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Replace the grants of a role (the whole set, each with a reach).
         * @description Permission: `platform.role.manage` (scope ALL). Rules (spec 06 §2.1, D2), checked on the server:
         *     403 FORBIDDEN with one detail per offending code (`field` = the code, `code` NOT_HELD) when the
         *     caller adds a code, or widens a reach, of a permission he does not hold over the whole company;
         *     403 FORBIDDEN `grants` SELF_ESCALATION when the caller adds anything to a role he holds himself
         *     (removing is allowed); 409 CONFLICT `expected_version` STALE_VERSION when the role changed since it
         *     was read; 400 `role_code` READ_ONLY for `owner`; 400 per code UNKNOWN_PERMISSION, DUPLICATE, or
         *     NOT_SCOPED (SELF / TEAM on a permission that is not about people). A refusal for NOT_HELD or
         *     SELF_ESCALATION writes `security_alert.role.denied`. Audited (`access.role.grants_update`,
         *     before/after + reason); adding a sensitive permission also writes
         *     `security_alert.role.sensitive_grant`. Takes effect on every holder's next request.
         */
        put: operations["replaceRoleGrants"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/access/roles/{role_code}/restore-defaults": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Put a default role back to its shipped grants (all at reach ASSIGNED).
         * @description Permission: `platform.role.manage` (scope ALL). Default roles except `owner` (400 `role_code`
         *     READ_ONLY / NOT_SYSTEM_ROLE). Same NOT_HELD / SELF_ESCALATION / STALE_VERSION rules as replacing
         *     grants. Audited (`access.role.restore_defaults`, before/after).
         */
        post: operations["restoreRoleDefaults"];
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
    "/v1/access/users/{membership_id}/effective-permissions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * What one user can really do - every permission held, its effective reach and why.
         * @description Permissions: `platform.user.read` + `platform.role.read` (scope ALL), or none for the caller's own
         *     membership (spec 06 D4). Effective reach = grant reach x assignment scope, union over roles (T-0145).
         *     404 when the membership is not one of the company's.
         */
        get: operations["getEffectivePermissions"];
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
         *     (`role_code` UNKNOWN_ROLE, `legal_entity_id` / `org_unit_id` REQUIRED / NOT_ALLOWED / UNKNOWN,
         *     `scope` OWNER_REQUIRES_ALL when `owner` is given any scope but ALL); ORG_UNIT covers the unit
         *     and every unit below it (T-0145); 409 CONFLICT `role_code` ALREADY_ASSIGNED. Audited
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
        /**
         * Change the data scope of a role a user already holds (one atomic change).
         * @description Same permission and rules as assigning (T-0145): `platform.role.assign` (scope ALL), the caller
         *     holds every permission of the role under a scope covering both the old and the new scope, `owner`
         *     only at ALL (400 `scope` OWNER_REQUIRES_ALL). 404 when the user does not hold the role; 400 names
         *     invalid fields (`legal_entity_id` / `org_unit_id` REQUIRED / NOT_ALLOWED / UNKNOWN). The
         *     assignment keeps its id. Audited (`access.role_assignment.update`, before/after) with a security
         *     alert (`security_alert.role_assignment.update`).
         */
        put: operations["changeRoleScope"];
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
    "/v1/access/users/{membership_id}/roles/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Dry run of an assignment - how many employees each permission of the role would reach.
         * @description Permission: `platform.role.assign` (scope ALL). Same body and validation as assigning; writes
         *     nothing and checks no escalation rule. `people` is null for a permission that is not about people
         *     (company-wide codes).
         */
        post: operations["previewRoleAssignment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/alerts/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description The company's proactive-alert settings. Needs `platform.settings.read`. */
        get: operations["getAlertSettings"];
        /** @description Replaces the company's proactive-alert settings (company settings `alerts.*`; one audit event per changed key). Needs `platform.settings.update`. 422 with field codes OUT_OF_RANGE / DUPLICATE / INVALID_VALUE. */
        put: operations["updateAlertSettings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/all-requests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listAllRequests"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/all-requests/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportAllRequests"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/chains/{chain_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateApprovalChain"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/delegations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listDelegations"];
        put?: never;
        post: operations["createDelegation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/delegations/{delegation_id}/revoke": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["revokeDelegation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/history": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listApprovalHistory"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/inbox": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listApprovalInbox"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listRequestTypes"];
        put?: never;
        post: operations["createRequestType"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/{request_type_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getRequestType"];
        put: operations["updateRequestType"];
        post?: never;
        /** @description Deletes a company-defined type that was never published, with its draft form and chains (T-0147). Audited. */
        delete: operations["deleteRequestType"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/{request_type_id}/after-approval": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateRequestAfterApproval"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/{request_type_id}/audience": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateRequestAudience"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/{request_type_id}/audience/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["previewRequestAudience"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/{request_type_id}/chains": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listApprovalChains"];
        put?: never;
        post: operations["createApprovalChain"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/{request_type_id}/form": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getRequestForm"];
        put: operations["updateRequestForm"];
        post?: never;
        delete: operations["discardRequestFormDraft"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/{request_type_id}/publish": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["publishRequestType"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/{request_type_id}/publish/check": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["checkRequestTypePublish"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/request-types/available": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listAvailableRequestTypes"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/requests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listMyRequests"];
        put?: never;
        post: operations["submitRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/requests/{request_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getRequest"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/requests/{request_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["cancelRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/requests/{request_id}/decision": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["decideRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/requests/{request_id}/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["downloadRequestPdf"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/requests/{request_id}/remind": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["remindRequestApprover"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/requests/{request_id}/resubmit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["resubmitRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/approvals/requests/dry-run": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["dryRunRequest"];
        delete?: never;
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
    "/v1/custody/assets": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listCustodyAssets"];
        put?: never;
        post: operations["createCustodyAsset"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assets/{asset_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getCustodyAsset"];
        put: operations["updateCustodyAsset"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assets/{asset_id}/maintenance": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["setCustodyAssetMaintenance"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assets/{asset_id}/retire": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["retireCustodyAsset"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listCustodyAssignments"];
        put?: never;
        post: operations["assignCustody"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getCustodyAssignment"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}/acknowledge": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["acknowledgeCustody"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["cancelCustodyHandover"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}/correct": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["correctCustodyHandover"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}/dispute": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["disputeCustody"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}/expected-return": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["setCustodyExpectedReturn"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}/receipt/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["downloadCustodyReceiptPdf"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}/return": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["returnCustody"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/assignments/{assignment_id}/transfer": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["transferCustody"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/employees/{employee_id}/clearance": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getCustodyClearance"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/employees/{employee_id}/clearance/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["downloadCustodyClearancePdf"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/requests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listCustodyRequests"];
        put?: never;
        post: operations["createCustodyRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/requests/{request_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getCustodyRequest"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/requests/{request_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["cancelCustodyRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/summary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getCustodySummary"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/types": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listCustodyTypes"];
        put?: never;
        post: operations["createCustodyType"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/types/{type_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateCustodyType"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/custody/undertaking": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getCustodyUndertaking"];
        put: operations["updateCustodyUndertaking"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/objections": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listObjections"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/objections/{objection_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getObjection"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/objections/{objection_id}/decision": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["decideObjection"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/violation-types": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listViolationTypes"];
        put?: never;
        post: operations["createViolationType"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/violation-types/{violation_code}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateViolationType"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/violations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listViolations"];
        put?: never;
        post: operations["recordViolation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/violations/{violation_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getViolation"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/violations/{violation_id}/timeline": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getViolationTimeline"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/discipline/violations/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["previewPenalty"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/eos/rules": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listEosRules"];
        put?: never;
        post: operations["createEosRulesVersion"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/eos/settlements": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listEosSettlements"];
        put?: never;
        post: operations["createEosSettlement"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/eos/settlements/{settlement_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEosSettlement"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/eos/settlements/{settlement_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["cancelEosSettlement"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/eos/settlements/{settlement_id}/custody": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["resolveEosSettlementCustody"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/eos/settlements/{settlement_id}/document": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEosSettlementDocument"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/eos/settlements/{settlement_id}/recalculate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["recalculateEosSettlement"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/eos/settlements/{settlement_id}/submit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["submitEosSettlement"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/files": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description The files of one record, oldest first (at most 10; removed files are left out). 403 when the module that owns the record does not let the caller see its files, or no module answers for `owner_type`. `unsent`: the caller's own files under that id. `approval_request`: all files of a request's file fields, for the people who see its answers; the answers say which file belongs to which field. */
        get: operations["listFiles"];
        put?: never;
        /** @description Step 1 of 2: declares a file for a record. 415 `content_type` TYPE_NOT_ALLOWED (only PDF, JPEG and PNG); 413 `size_bytes` FILE_TOO_LARGE (over 10 MiB) or 400 EMPTY_FILE; 400 `file_name` INVALID_NAME / EXTENSION_MISMATCH; 400 `sha256` INVALID_FORMAT; 409 `owner_id` TOO_MANY_FILES (10 per record); 403 when the module that owns the record refuses; 503 when file storage is not set up. Audited. For a request that is not sent yet: `owner_type` `unsent` and a new random `owner_id` per field; only the sender sees the file, the request takes it over when it is sent, and it is removed after 24 hours if none does. At most 30 such files per person (409 `owner_id` TOO_MANY_UNSENT). */
        post: operations["registerFile"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/files/{file_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description One file. Ask again while it is QUARANTINED. 404 for a file the caller may not see. */
        get: operations["getFile"];
        put?: never;
        post?: never;
        /** @description Removes the file; its bytes are deleted from storage afterwards. 409 `file` LEGAL_HOLD while it is under a legal hold; 404 for a file the caller may not see. Audited. */
        delete: operations["removeFile"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/files/{file_id}/check": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Has a file checked again whose check could not be done (SCAN_FAILED), for example while the scanner was down. The module that owns the record decides who may ask: payroll as for attaching, while the run is open (409 RUN_NOT_OPEN); a request, whoever sees its answers. The file stays closed until it is CLEAN. Pressed again while it is being checked or after it passed: the file as it is. 409 `status` HARMFUL (never checked again) / NOT_UPLOADED. */
        post: operations["checkFileAgain"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/files/{file_id}/content": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** @description Step 2 of 2: the raw bytes, exactly `size_bytes` of them, sent by the person who registered the file. 413 FILE_TOO_LARGE when more arrive; 400 `content` SIZE_MISMATCH / CHECKSUM_MISMATCH; 415 `content` CONTENT_TYPE_MISMATCH when the bytes are not of the declared type; 409 `status` ALREADY_UPLOADED; 503 when storage does not answer or too many transfers run (retry). After a refusal the file stays AWAITING_UPLOAD. */
        put: operations["uploadFileContent"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/files/{file_id}/links": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description A download link that works for 60 seconds and only for the signed-in person who asked for it. 409 `status` NOT_UPLOADED / BEING_CHECKED / HARMFUL / CHECK_FAILED when the file is not CLEAN. */
        post: operations["createFileLink"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/files/links/{token}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description The file behind a link, as an attachment that is not cached; `Content-Type` is the file's own type. 404 for an expired link, another person and another company. Audited. */
        get: operations["openFileLink"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/day-count": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["countLeaveDays"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/employees/{employee_id}/balance-adjustments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["adjustLeaveBalance"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/employees/{employee_id}/balances": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listLeaveBalances"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/holidays": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listHolidays"];
        put?: never;
        post: operations["createHoliday"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/holidays/{holiday_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete: operations["deleteHoliday"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/me": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getMyLeave"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/requests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listLeaveRequests"];
        put?: never;
        post: operations["submitLeaveRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/requests/{leave_request_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getLeaveRequest"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/requests/{leave_request_id}/cancellation": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["previewLeaveCancellation"];
        put?: never;
        post: operations["cancelApprovedLeave"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/types": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listLeaveTypes"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/leave/types/{leave_type_code}/versions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["createLeaveTypeVersion"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/letters": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listLetters"];
        put?: never;
        post: operations["requestLetter"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/letters/{letter_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getLetter"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/letters/{letter_id}/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["downloadLetterPdf"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/letters/{letter_id}/revoke": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["revokeLetter"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/letters/templates": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listLetterTemplates"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/letters/templates/{letter_type}/{language}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateLetterTemplate"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/letters/verify/{code}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["verifyLetter"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listLoans"];
        put?: never;
        post: operations["requestLoan"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getLoan"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["cancelLoan"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/change-requests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listLoanChangeRequests"];
        put?: never;
        post: operations["requestLoanChange"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/change-requests/{request_id}/close": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["closeLoanChangeRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/change-requests/{request_id}/withdraw": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["withdrawLoanChangeRequest"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/disburse": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["disburseLoan"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/disbursement/corrections": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["correctLoanDisbursement"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/postpone": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["postponeLoanInstallments"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/reschedule": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["rescheduleLoan"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/reschedule/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["previewLoanReschedule"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/settle": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["settleLoanEarly"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/statement/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["downloadLoanStatementPdf"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/{loan_id}/timeline": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getLoanTimeline"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["previewLoan"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/loans/summary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getLoanSummary"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/attendance-months/{month}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description The caller's own month (the person comes from the session, never from the address): whether the sheet is confirmed, his
         *     totals, his days that need something or were decided with the reason, and the differences added to a later salary. When
         *     he moved to another legal entity in the month, both parts count as one and it is confirmed when both are.
         *     Needs `time.attendance.read`. Never a manager's opinion, another person or the company's policy. 404 when the user is
         *     not linked to an employee; 400 `month` INVALID_FORMAT or IN_THE_FUTURE.
         */
        get: operations["getMyAttendanceMonth"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/notifications": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Your own in-app notifications (never anyone else's): unread first, then newest first. Needs `alerts.notification.read_own` (every default role). A notification carries a kind code, the record it is about and a few parameters; the UI writes the sentence in Arabic or English. */
        get: operations["listMyNotifications"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/notifications/{notification_id}/read": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Marks one of your notifications read. 404 when it is unknown or not yours (the two are not told apart). Idempotent. */
        post: operations["markMyNotificationRead"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/notifications/read-all": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Marks every one of your unread notifications read. Idempotent. */
        post: operations["markAllMyNotificationsRead"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/notifications/unread-count": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description How many of your notifications you have not read (the bell badge). Needs `alerts.notification.read_own` (every default role). */
        get: operations["getMyUnreadNotificationCount"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/payslips": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listMyPayslips"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/payslips/{run_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getMyPayslip"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/payslips/{run_id}/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["downloadMyPayslipPdf"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/schedule": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description The caller's own PUBLISHED schedule (never drafts), with holidays, approved leave and special cases. Needs `time.attendance.read` covering oneself (SELF is enough). 404 when the caller is not linked to an employee. */
        get: operations["getMySchedule"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/summary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getMySummary"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/violations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listMyViolations"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/violations/{violation_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getMyViolation"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/violations/{violation_id}/acknowledge": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["acknowledgeMyViolation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/violations/{violation_id}/objection": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["fileMyObjection"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/violations/{violation_id}/objection/withdraw": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["withdrawMyObjection"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/violations/{violation_id}/statement": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["submitMyViolationStatement"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/me/violations/{violation_id}/timeline": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getMyViolationTimeline"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/company-entry-names": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description The company's own addition and deduction names: every name HR typed so far, the stopped ones too. The
         *     listed types every company has are in `/v1/payroll/entry-names`. Needs `payroll.run.manage`.
         */
        get: operations["listCompanyEntryNames"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/company-entry-names/{code}": {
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
         * @description Renames a name, stops using it, or uses it again. A name is never deleted. Needs `payroll.run.manage`.
         *     404 unknown code. A rename shows at once in the entries of open runs; a CALCULATED run that uses the name
         *     gets `needs_recalculation`. Runs that were sent for approval and their payslips keep the old name. 400
         *     as for the name of a new entry (RESERVED_NAME, TOO_LONG, …); 409 `name_ar` NAME_TAKEN when the company
         *     has this name already (also a stopped one), LISTED_NAME for the name of a listed type.
         */
        patch: operations["updateCompanyEntryName"];
        trace?: never;
    };
    "/v1/payroll/employees/{employee_id}/pay": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEmployeePay"];
        put?: never;
        post: operations["createPayComponent"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/employees/{employee_id}/pay-history": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEmployeePayHistory"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/entry-names": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["suggestPayrollEntryNames"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/gosi-rates": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listGosiRates"];
        put?: never;
        post: operations["createGosiRate"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/months/check": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getPayrollMonthCheck"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/months/state": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getPayrollMonthState"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/pay-components/{component_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete: operations["deletePayComponent"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listPayrollRuns"];
        put?: never;
        post: operations["createPayrollRun"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getPayrollRun"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/calculate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["calculatePayrollRun"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/columns": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getPayrollRunColumns"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/comparison": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getPayrollComparison"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/entries": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listPayrollEntries"];
        put?: never;
        post: operations["createPayrollEntry"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/entries-excel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description Step 3 of the entry file: the same file once more, with the `check` value of the answer that showed the
         *     rows. Saves every READY row as an entry, all or none; calculate the run again afterwards.
         *     Needs `payroll.run.manage`. 404 unknown run; 409 `status` RUN_NOT_OPEN once the run was sent for approval.
         *     409 `check` CHANGED when the READY rows are no longer the ones that were shown (check again and show
         *     them). The same file twice adds nothing: a row that the run already holds is ALREADY_SAVED, so a repeat
         *     answers 200 with `saved` 0. 400 `file` NOTHING_TO_SAVE when every row is refused. Refuses a file as
         *     `checkPayrollEntryFile` does.
         */
        post: operations["savePayrollEntryFile"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/entries-excel/check": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description Step 2 of the entry file: what saving it would do, row by row. Writes nothing and keeps no copy of the
         *     file. The bytes of an `.xlsx`, at most 2 MiB and 1000 filled rows; the columns are found by their
         *     header, in any order; formulas are never calculated (the value saved in the file counts).
         *     Needs `payroll.run.manage`. 404 unknown run; 409 `status` RUN_NOT_OPEN once the run was sent for approval.
         *     The whole file is refused with one `file` code: EMPTY_FILE (nothing filled in), NOT_XLSX (also an .xls
         *     or a file with a password), MISSING_COLUMNS (and the field of each one with MISSING_COLUMN),
         *     REPEATED_COLUMNS (REPEATED_COLUMN), TOO_MANY_ROWS; 413 `file` TOO_LARGE.
         */
        post: operations["checkPayrollEntryFile"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/entries-excel/refused": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description The refused rows of the file as a new Excel file, as they were typed, each with its reason in Arabic in
         *     the last column. Corrected, it is checked and saved like any other file. Send the file before or after
         *     saving it; nothing is written. 400 `file` NOTHING_REFUSED when no row is refused.
         *     Needs `payroll.run.manage`. 404 unknown run; 409 `status` RUN_NOT_OPEN once the run was sent for approval.
         */
        post: operations["downloadRefusedPayrollEntries"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/entries-excel/template": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description Step 1 of the entry file: the Excel template of this run, one row per employee with number and name; kind
         *     and name have a list to choose from, and any other name may be typed. Rows left empty are skipped, and a
         *     row may be copied for a second entry of the same employee.
         *     Needs `payroll.run.manage`. 404 unknown run; 409 `status` RUN_NOT_OPEN once the run was sent for approval.
         */
        get: operations["downloadPayrollEntryTemplate"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/entries/{entry_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete: operations["deletePayrollEntry"];
        options?: never;
        head?: never;
        patch: operations["updatePayrollEntry"];
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/entries/bulk": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["createPayrollEntries"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/lock": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["lockPayrollRun"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/payslips": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listPayslips"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/payslips/{employee_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getPayslip"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/payslips/{employee_id}/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["downloadPayslipPdf"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/payslips/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["createPayslipsPdf"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/review": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["reviewPayrollRun"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/payroll/runs/{run_id}/wps-file": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["exportWpsFile"];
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
    "/v1/people/employee-drafts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `people.employee.write` for the whole company. People whose entry was not finished. They are not employees and count nowhere. Everybody with this right sees the drafts of the whole company. */
        get: operations["listEmployeeDrafts"];
        put?: never;
        /** @description Needs `people.employee.write` for the whole company. Saves a half-entered person, encrypted. Nothing is required and nothing is checked but the size (400 `data` TOO_LONG above 16 KB). 409 `drafts` LIMIT_REACHED at 100 open drafts. Audited with the names of the fields, without values. */
        post: operations["createEmployeeDraft"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employee-drafts/{draft_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `people.employee.write` for the whole company. 404 for an unknown draft and for one that has ended. */
        get: operations["getEmployeeDraft"];
        /** @description Needs `people.employee.write` for the whole company. Full replace. 409 `version` DRAFT_CHANGED when somebody saved meanwhile. */
        put: operations["updateEmployeeDraft"];
        post?: never;
        /** @description Needs `people.employee.write` for the whole company. Audited. */
        delete: operations["deleteEmployeeDraft"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employee-drafts/{draft_id}/finish": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `people.employee.write` for the whole company. Makes the employee, and his first contract when `contract` is filled in, and deletes the draft: all or nothing. 400 names every missing (REQUIRED) or wrong field; those of the contract begin with `contract.`. The other refusals are those of `createEmployee`. Audited. */
        post: operations["finishEmployeeDraft"];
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
    "/v1/people/employees/{employee_id}/contact": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEmployeeContact"];
        put: operations["updateEmployeeContact"];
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
    "/v1/people/employees/{employee_id}/dependants": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listDependants"];
        put?: never;
        post: operations["createDependant"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/dependants/{dependant_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateDependant"];
        post?: never;
        delete: operations["deleteDependant"];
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
    "/v1/people/employees/{employee_id}/emergency-contacts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listEmergencyContacts"];
        put?: never;
        post: operations["createEmergencyContact"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/emergency-contacts/{contact_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateEmergencyContact"];
        post?: never;
        delete: operations["deleteEmergencyContact"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/employment-changes": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listEmployeeEmploymentChanges"];
        put?: never;
        post: operations["createEmploymentChange"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/employment-changes/{change_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["cancelEmploymentChange"];
        delete?: never;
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
    "/v1/people/employees/{employee_id}/home": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEmployeeHome"];
        put: operations["updateEmployeeHome"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/overview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description The first page of a person's file: where he is today, his job, what is missing, what ends within 90
         *     days, and the requests and tasks that wait. Needs `people.employee.read` for the whole company.
         *     Every other part needs the right of its own screen on this person (`time.attendance.read`,
         *     `leave.request.read`, `approvals.request.read`, `tasks.task.read`, `people.personal.read`): without it
         *     its `state` is CLOSED and the part is empty, whether or not something is there. FAILED = it could not
         *     be loaded; the rest of the page is still right.
         */
        get: operations["getEmployeeOverview"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/qualifications": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listQualifications"];
        put?: never;
        post: operations["createQualification"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/qualifications/{qualification_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateQualification"];
        post?: never;
        delete: operations["deleteQualification"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/summary/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `people.employee.read` for the whole company; the parts HOME, EMERGENCY and DEPENDANTS also `people.personal.read`. Without the right to one chosen part the whole paper is refused (403). Pay and IBAN stand only in PAY, identity numbers only in IDENTITY_NUMBERS. Audited with the parts; opening private parts is audited as on the screen. */
        post: operations["createEmployeeSummaryPdf"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/{employee_id}/user-link": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["linkEmployeeUser"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employees/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description The employee list as an Excel workbook: exactly the people `listEmployees` finds with the same filters, with
         *     the columns you chose, in your order. Needs `people.employee.read`. At most 10,000 people (400
         *     `TOO_MANY_ROWS` on `columns` above that). Audited with the filters, the columns and the number of
         *     people; of a search only that there was one.
         */
        get: operations["exportEmployees"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/employment-changes": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listEmploymentChanges"];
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
    "/v1/people/org-units/{org_unit_id}/head": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * @description Sets or clears the head of an org unit (T-0171), audited. Needs `people.employee.write`. New
         *     DEPARTMENT_HEAD approval steps use him from now on; requests already waiting keep their approver.
         *     404 unknown unit; 400 `employee_id` NOT_FOUND / INACTIVE, `since` IN_THE_FUTURE / BEFORE_HIRE_DATE /
         *     NOT_ALLOWED (a date without a head).
         */
        put: operations["setOrgUnitHead"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/org-units/without-head": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description The org units whose own head cannot approve (T-0171): no head set, the head is no longer an active
         *     employee, or he has no active user. `covered_by_org_unit_id` = the nearest unit above with a head who can.
         *     Needs `people.employee.read`.
         */
        get: operations["listOrgUnitsWithoutHead"];
        put?: never;
        post?: never;
        delete?: never;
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
    "/v1/people/team": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description The caller's own reporting line (T-0140): the ACTIVE employees under his employee record in the
         *     manager chain (direct reports and theirs, 10 levels), by employee code — display names and employee
         *     code only. Nobody outside the line is ever returned (empty for a user without an employee record or
         *     without reports); the only check is `selfservice.summary.read` (every default role). For the
         *     manager's team views (calendar, balances, daily board, monthly summary, punches) without
         *     `people.employee.read`.
         */
        get: operations["listMyTeam"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/work-locations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listWorkLocations"];
        put?: never;
        post: operations["createWorkLocation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/people/work-locations/{work_location_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["updateWorkLocation"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listReports"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/attendance": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getAttendanceReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/attendance/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportAttendanceReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/discipline": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getDisciplineReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/discipline/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportDisciplineReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/eos-liability": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEosLiabilityReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/eos-liability/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportEosLiabilityReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/expiring-documents": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getExpiringDocumentsReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/expiring-documents/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportExpiringDocumentsReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/headcount": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getHeadcountReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/headcount/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportHeadcountReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/leave": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getLeaveReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/leave/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportLeaveReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/loans": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getLoansReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/loans/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportLoansReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/payroll": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getPayrollReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/payroll/handover/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["createPayrollHandoverPdf"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/payroll/handover/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["createPayrollHandoverXlsx"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/reports/payroll/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["exportPayrollReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/settings/hub": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The settings hub cards the caller may open (spec 08 §1, §2.1).
         * @description A section is listed only when the caller holds its read or change permission with scope ALL
         *     (spec 08 §2.1); hidden sections are not counted anywhere. The hub never grants anything.
         */
        get: operations["getSettingsHub"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/settings/setup": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * The company setup checklist, computed from data (spec 08 §3).
         * @description Permission: `platform.company.update` (owner and HR admin by default). Steps whose section the
         *     caller may not read are left out.
         *     Hide the checklist with `updateCompanySettings` key `setup.checklist_hidden`.
         */
        get: operations["getSettingsSetup"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/task-progress": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description How far the tasks of an approved request are, as two numbers (T-0199): for its requester, for who took part in deciding it, and for `tasks.rule.manage`. Anyone else gets 403. No title, person or answer. */
        get: operations["getTaskProgress"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/task-rule-runs": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `tasks.rule.manage`. What each rule did for each event and why, newest first (T-0199): the plan as it was that day, each step with its outcome and task number. No answers and no names: those are read on the task. */
        get: operations["listTaskRuleRuns"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/task-rules": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `tasks.rule.manage`. The seeded rules are created on first use; `events` is the event catalog. */
        get: operations["listTaskRules"];
        put?: never;
        /** @description Needs `tasks.rule.manage`. Applies to new events only. Audited. */
        post: operations["createTaskRule"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/task-rules/{rule_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** @description Needs `tasks.rule.manage`; the event code of a rule never changes and the proof of an event with a record state cannot be turned off (D1). 409 STATE_CHANGED when `version` is stale. Applies to new events only. Audited. */
        put: operations["updateTaskRule"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/task-series/{series_id}/stop": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description The creator stops future occurrences; existing ones stay. */
        post: operations["stopTaskSeries"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/task-templates": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `tasks.task.create` (read) or `tasks.template.manage`. The seeded templates are created on first use. */
        get: operations["listTaskTemplates"];
        put?: never;
        /** @description Needs `tasks.template.manage`. Audited. */
        post: operations["createTaskTemplate"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/task-templates/{template_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** @description Needs `tasks.template.manage`; 409 STATE_CHANGED when `version` is stale. Audited. */
        put: operations["updateTaskTemplate"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/task-templates/{template_id}/archive": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `tasks.template.manage`. Existing tasks keep it. Audited. */
        post: operations["archiveTaskTemplate"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description MINE (default) = tasks assigned to me plus the pool tasks of roles I hold; GIVEN = manual tasks I created; ALL = tasks of people in my `tasks.task.read` reach (403 without it). Open states only unless `state` or `include_closed` is given. Newest first. Each item keeps the four people apart (spec 11 Rule S). RECEIVED = done tasks whose result was sent to me: rows with `result_only`, `q` finds title and number, any other filter than `state` is refused (422 NOT_ALLOWED). */
        get: operations["listTasks"];
        put?: never;
        /** @description A manual task (needs `tasks.task.create`). Assignment limits (D6) are checked on the server: anyone may assign to himself; without `tasks.task.create_any` only to his own team and his direct manager (422 `assignee_membership_id` OUT_OF_REACH); role pools need `tasks.task.create_any`. `close_on_record` makes it record-proven (Rule P). With `repeat` the task is the first occurrence of a series. */
        post: operations["createTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Readable by the assignee, the creator, members of the pool role, or `tasks.task.read` reach on the subject; 404 otherwise. The linked record's facts only when the caller may read that record (D3). A person who is only told the result of a done task reads that alone (`result_only`). */
        get: operations["getTask"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /** @description The creator edits an open manual task (all fields replaced). 409 STATE_CHANGED when `version` is stale. */
        patch: operations["updateTask"];
        trace?: never;
    };
    "/v1/tasks/{task_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description The creator cancels his manual task, `tasks.task.manage` any task in reach; `reason` required. */
        post: operations["cancelTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/checklist": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** @description The creator or the assignee replaces the checklist of an open task (add, edit, reorder, remove); items keep their tick when their `id` is sent. */
        put: operations["replaceTaskChecklist"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/checklist/{item_id}": {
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
        /** @description The assignee or the creator ticks / unticks one item. In CHECKLIST proof mode the last tick closes the task (closed_as CHECKLIST). */
        patch: operations["tickTaskChecklistItem"];
        trace?: never;
    };
    "/v1/tasks/{task_id}/close-unproven": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `tasks.task.close_unproven` covering the subject. Closes a record-proven task without its proof; `reason` 10–500 characters required. The task keeps the UNPROVEN mark forever; the act is audited. */
        post: operations["closeTaskUnproven"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/comments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listTaskComments"];
        put?: never;
        /** @description Any reader of the task. Mentioned people who can read the task get TASK_MENTION (never the text). */
        post: operations["addTaskComment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/comments/{comment_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /** @description The author deletes his own comment; its text is erased and a placeholder stays. */
        delete: operations["deleteTaskComment"];
        options?: never;
        head?: never;
        /** @description The author edits his own comment within 15 minutes (409 EDIT_WINDOW_PASSED). */
        patch: operations["editTaskComment"];
        trace?: never;
    };
    "/v1/tasks/{task_id}/done": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description The assignee marks a SELF-proof task done. 409 NEEDS_PROOF for a record-proven task (it closes by its record), 409 NEEDS_CHECKLIST for a checklist task (it closes on the last tick). A task with `result_fields` (T-0199) needs its answers in `result` (422 `result.f1` REQUIRED / INVALID_VALUE / …; nothing changes) and every checklist item ticked first (409 NEEDS_CHECKLIST); the close then opens the next steps of its rule. */
        post: operations["completeTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listTaskEvents"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/reassign": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description To a person (`assignee_membership_id`) or back to / into a role pool (`pool_role_id`), exactly one. The creator and `tasks.task.manage` may; the assignee may hand it back to its pool or pass it on when the task allows it (D5). */
        post: operations["reassignTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/remind": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description The creator or `tasks.task.manage` reminds the assignee; once per 24 hours (409 REMINDED_RECENTLY). */
        post: operations["remindTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/reopen": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description The creator or `tasks.task.manage` reopens a task closed by hand (SELF, CHECKLIST, UNPROVEN, MANUAL cancel) within 30 days; `reason` required. A task proven by its record never reopens (409 NOT_REOPENABLE). */
        post: operations["reopenTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/start": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description The assignee starts (or resumes from WAITING) the task. */
        post: operations["startTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/take": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description A member of the pool role takes the task; 409 STATE_CHANGED when someone took it first. */
        post: operations["takeTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/{task_id}/wait": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description The assignee waits for someone else; `reason` 1–300 characters required. */
        post: operations["waitTask"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/assignees": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Whom the caller may give a task to (D6), by name: himself, his direct manager, his own team and — with `tasks.task.create_any` — every active employee with a user that grant covers (at most 50, himself first); `roles` only when he may use role pools (`tasks.task.create_any` or `tasks.task.manage`). For the new-task and reassign pickers and the @mention candidates. */
        get: operations["listTaskAssignees"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/bulk": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description One action on up to 100 tasks; each task is checked on its own (the same rules as the single action). */
        post: operations["bulkUpdateTasks"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/report": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `tasks.task.read` with scope ALL. Default period = this month; at most 366 days. */
        get: operations["getTaskReport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/tasks/summary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getTaskSummary"];
        put?: never;
        post?: never;
        delete?: never;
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
         * The company settings the caller may read, with default, change rights and last change.
         * @description Per key group (T-0146, spec 08 §5.2): a group is listed when the caller holds
         *     `platform.settings.read`, `platform.settings.update` or the group's change permission —
         *     LEAVE `leave.type.manage`, PAYROLL `payroll.component.manage`, ATTENDANCE `time.shift.manage`,
         *     DISCIPLINE `discipline.rule.manage`; every other group only the platform permissions.
         *     403 when no group is readable. `changed_at` / `changed_by` come from the latest audit event of the key.
         */
        get: operations["getCompanySettings"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Change some settings, all or none.
         * @description Permission per key (T-0146): `platform.settings.update`, or the key group's change permission
         *     (see `getCompanySettings`; SECURITY, GENERAL, DATES, WORK_DAYS, TODAY, ALERTS, SETUP need
         *     `platform.settings.update`). A key the caller may not change → 403 with field error
         *     `changes[i].key` NOT_ALLOWED; nothing is changed. The response lists the groups the caller may read.
         *     Each change names a `key` from `getCompanySettings`;
         *     `value: null` (or no `value`) restores the default. Field errors point at `changes[i].key`
         *     (UNKNOWN_SETTING, DUPLICATE) or `changes[i].value` (INVALID_VALUE, OUT_OF_RANGE, DUPLICATE,
         *     INCONSISTENT for rules across keys: idle timeout ≤ absolute session length; the week start is
         *     not a weekend day). Allowed values per key:
         *     `general.timezone` IANA zone id (default `Asia/Riyadh`) · `general.currency` `SAR` ·
         *     `general.default_language` `ar` | `en` · `display.calendar` `HIJRI_FIRST` | `GREGORIAN_FIRST` |
         *     `BOTH` · `display.digits` `WESTERN` | `ARABIC_INDIC` · `work.week_start` ISO weekday 1 (Monday)–7
         *     (Sunday, default) · `work.weekend_days` 0–6 distinct ISO weekdays (default [5, 6]) ·
         *     `work.weekly_hours` 1–48 · `payroll.attendance_source` `CONFIRMED_SHEET` | `LIVE` | `NONE` ·
         *     `payroll.early_leave_deduction` and `payroll.short_hours_deduction` `UNSET` | `NONE` | `MINUTE_RATE` ·
         *     `payroll.overtime_day_hours` `EIGHT_OR_CONTRACT` (default) | `CONTRACT` (see OvertimeDayRule) ·
         *     `payroll.missing_punch_deduction` `UNSET` | `NONE` · `payroll.attendance_difference_recovery`
         *     `ONE_BY_ONE` | `OFF` · `time.sheet_open_exceptions` `WARN` | `STOP` · `time.sheet_close_day` `MONTH_END`
         *     | `"20"`–`"28"` (text) · `approvals.remind_before_days` 0–14 (default 1; 0 = off) · `time.late_rounding_minutes` 0 | 5 | 10 | 15 · `security.session_idle_minutes` 5–60 (default 30) ·
         *     `security.session_absolute_minutes` 60–1440 (default 720) · `security.mfa_policy` `ADMINS` |
         *     `ALL_USERS` (OWNER and HR_ADMIN always need MFA) · `security.password_min_length` 12–128.
         *     Audited: one event per key whose value changes — `security_alert.setting.update` for
         *     `security.*` keys (a security alert), `tenancy.setting.update` for the others.
         */
        patch: operations["updateCompanySettings"];
        trace?: never;
    };
    "/v1/time/attendance/summary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getAttendanceSummary"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/corrections": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listAttendanceCorrections"];
        put?: never;
        post: operations["submitAttendanceCorrection"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/corrections/{correction_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getAttendanceCorrection"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/employee-rules": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Special cases (exempt from punching, Ramadan reduced hours). Needs `time.attendance.read`; only employees inside the caller's reach. */
        get: operations["listEmployeeRules"];
        put?: never;
        /** @description Needs `time.exemption.manage` on the employee. 409 `from` SHEET_CONFIRMED when the attendance sheet of a changed day is confirmed (T-0149). Audited. */
        post: operations["createEmployeeRule"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/employee-rules/{rule_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** @description Needs `time.exemption.manage` on the employee. 409 `from` SHEET_CONFIRMED when the attendance sheet of a changed day is confirmed (T-0149). Audited. */
        put: operations["updateEmployeeRule"];
        post?: never;
        /** @description Needs `time.exemption.manage` on the employee. 409 `from` SHEET_CONFIRMED when the attendance sheet of a changed day is confirmed (T-0149). Audited. */
        delete: operations["deleteEmployeeRule"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/employees/{employee_id}/attendance": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getEmployeeAttendance"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/patterns": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Work patterns of the company (T-0144), by code. Needs `time.attendance.read`. Ad-hoc patterns (custom times of one temporary assignment) and frozen versions are never listed. */
        get: operations["listWorkPatterns"];
        put?: never;
        /** @description Needs `time.shift.manage`. The code is generated by the server. Labour-law hour limits are returned as `warnings`, never refused. Audited. */
        post: operations["createWorkPattern"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/patterns/{pattern_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getWorkPattern"];
        /** @description Needs `time.shift.manage`. Replaces the pattern from `apply_from` (default tomorrow, never earlier); days before it keep the old version. The kind never changes (400 KIND_FIXED). 409 EARLIER_THAN_PENDING_CHANGE when a later change is already scheduled. Audited. */
        put: operations["updateWorkPattern"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/patterns/{pattern_id}/activate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `time.shift.manage`. It also counts again on the days since it was turned off. 409 `from` SHEET_CONFIRMED when people follow it on such a day and the attendance sheet of that day is confirmed (T-0149). Audited. */
        post: operations["activateWorkPattern"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/patterns/{pattern_id}/deactivate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `time.shift.manage`. From tomorrow on; past days keep it. 409 IN_USE (details field `people_count`) while a published schedule from tomorrow on uses it, 409 DEFAULT_PATTERN for the default. Audited. */
        post: operations["deactivateWorkPattern"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/punches": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listPunches"];
        put?: never;
        post: operations["createPunch"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/punches/import": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Imports the common biometric export file: one punch per line, `employee code, timestamp, direction` (or `employee code, date, time, direction`), separated by `,` `;` or TAB; an optional header line. Timestamps in local Saudi time (`YYYY-MM-DD HH:MM[:SS]`, `YYYY/MM/DD`, `DD/MM/YYYY`) or RFC 3339; direction IN/OUT, I/O, 0/1, CHECK IN/CHECK OUT, C/IN/C/OUT. Valid lines are stored (a punch already stored is skipped), bad lines are reported by line number and code only. */
        post: operations["importPunches"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/roster": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `time.roster.read`; only employees inside the caller's reach (SELF / TEAM / scope) are listed. The resolved published schedule of each date, plus the draft change of each date when `include_drafts` is set (needs `time.roster.assign`). Paged by employee (code order). */
        get: operations["getRoster"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/roster/changes": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `time.roster.assign` on every employee (company-wide for an org unit). Creates DRAFT assignments only; nothing changes until published. 409 CONFLICT with one detail per overlapping temporary schedule (field = employee id, code `OVERLAP_<from yyyymmdd>_<to yyyymmdd>`) unless `replace_overlaps`; a date before today needs `time.roster.change_past` (403, detail `from` PAST_DATE) and a `change_reason`, and is refused inside a locked payroll month (409, detail `from` PAYROLL_LOCKED) or on a day whose attendance sheet is confirmed (409, detail `from` SHEET_CONFIRMED, T-0149). Custom times need `time.shift.manage`. Audited. */
        post: operations["createRosterChanges"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/roster/changes/{assignment_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /** @description Needs `time.roster.assign`. Drafts only (a published one → 409 PUBLISHED; use unpublish). Audited. */
        delete: operations["deleteRosterChange"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/roster/discard": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `time.roster.assign`. Deletes every draft change in the range and filter that the caller reaches. The published roster stays as it is. Audited. */
        post: operations["discardRosterDrafts"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/roster/export": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `time.roster.read`. The published roster as CSV (UTF-8), same filters as the roster, every employee of the filter (no paging). Audited. */
        get: operations["exportRoster"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/roster/publish": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `time.roster.publish`. Makes the drafts of the range and filter effective in one batch, notifies the affected employees (SCHEDULE_PUBLISHED, ids only) unless `notify` is false or the company switched it off, and audits `time.roster.publish` with counts and range. A draft that starts before today needs `time.roster.change_past` and is refused inside a locked payroll month, and on a day whose attendance sheet is confirmed (409, detail `from` SHEET_CONFIRMED, T-0149). */
        post: operations["publishRoster"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/roster/publish/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `time.roster.publish`. The drafts a publish of this range and filter would make effective, and the labour-law warnings of the resulting schedule (never blocking). */
        post: operations["previewRosterPublish"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/roster/unpublish": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Needs `time.roster.publish`. Returns published changes that start after today to draft (409 PAST_DATE for one that already started). Audited. */
        post: operations["unpublishRoster"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheet-differences": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description Days that changed after their sheet was confirmed: what was paid and what is true now. Needs `time.attendance.read`
         *     beyond one's own record; only the people in reach. PENDING ones wait for HR, oldest day first.
         */
        get: operations["listTimeSheetDifferences"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheet-differences/{difference_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description One difference in any status, VOID included, for whoever can see it in the list: `time.attendance.read` beyond one's own
         *     record, covering the person. 404 for an unknown id and for a person outside the caller's reach.
         */
        get: operations["getTimeSheetDifference"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheet-differences/{difference_id}/decide": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description Needs `time.sheet.manage` covering the person; nobody decides his own (403 OWN_RECORD; the account owner may). ADD puts
         *     the difference on the sheet of `target_month` (payroll does not read it before part 3 of T-0149, and nobody is told until
         *     then); IGNORE and SETTLE_OUTSIDE need a reason. It is
         *     final: a later change of the same day makes a new difference. 404 for an unknown id and for a person outside the
         *     caller's reach. 409 `difference_id` ALREADY_DECIDED, or SHEET_REOPENED when the sheet of the day is no longer confirmed
         *     by the same version; 409 `facts_key` DAY_CHANGED; with ADD also 409 `action` NO_OPEN_SHEET (no later month has an open sheet whose pay run was not sent),
         *     NOT_ON_SHEET (he is not employed there in that month), RECOVERY_OFF (it goes against the employee and the company does
         *     not recover differences) or PAYROLL_BUSY; 400 `accepted_minutes` REQUIRED / INVALID_VALUE; 400 `reason` REQUIRED /
         *     INVALID_LENGTH. Audited without the reason.
         */
        post: operations["decideTimeSheetDifference"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description Which attendance sheets of a month the caller may work on: one entry per legal entity with at least one person in
         *     his reach. Needs one of `time.sheet.review`, `time.sheet.manage`, `time.sheet.confirm`. A legal entity where he
         *     reaches nobody is not listed. The open rows are in `getTimeSheet`. 400 `month` INVALID_FORMAT or IN_THE_FUTURE.
         */
        get: operations["listTimeSheets"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description The monthly attendance sheet of one legal entity (T-0149, spec ux/15): status, counts, policy, reviewed teams.
         *     Needs `time.attendance.read` beyond one's own record (403 for a caller who reaches only himself). Counts cover
         *     only the people in reach. Days are computed live up to yesterday or the closing day, whichever is earlier; a
         *     confirmed sheet shows the stored days, which never change. 404 for an unknown legal entity; 400 `month`
         *     INVALID_FORMAT or IN_THE_FUTURE.
         */
        get: operations["getTimeSheet"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/confirm": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description Needs `time.sheet.confirm` covering every person on the sheet. Stores the numbers as a new version that never changes,
         *     records who and when, and tells the employees. Refusals, in this order: 403 `employees` OUT_OF_REACH; 409 `month`
         *     ALREADY_CONFIRMED (the sheet says by whom and when); 409 `month` NOT_OVER (possible from the day after `closes_on`);
         *     409 `without_effect` HAS_PUNCHES; 409 `facts_key` SHEET_CHANGED (the numbers changed since they were read: show the new
         *     ones and ask again); 409 ITEMS_OPEN with field `differences` (differences of earlier months wait) or `items` (a row that
         *     must be decided is open, or any row while `time.sheet_open_exceptions` is STOP). `without_effect` confirms a month
         *     without any punch with no effect on pay and needs a reason. Audited without the reason. It changes no pay by itself.
         */
        post: operations["confirmTimeSheet"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/decisions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description Needs `time.sheet.manage` covering the person. 1–200 decisions (400 `decisions` REQUIRED / TOO_MANY). Each carries
         *     the `facts_key` of the row it was based on.
         *     One decision: 200, or the error itself: 409 DAY_CHANGED (read the row again), 409 ALREADY_DECIDED, 409
         *     NOT_APPLICABLE, 403 OWN_RECORD (nobody decides his own record; the account owner may), 403 OUT_OF_REACH (also
         *     for an unknown person, unless the caller reaches the whole company), 404 for a person who is not on the sheet,
         *     400 REASON_REQUIRED / INVALID_REASON / INVALID_MINUTES. The code is in
         *     `details[0].code`, the field is `decisions[0].…`. Several decisions: always 200, with the result of each row; the
         *     good rows are saved. 409 SHEET_CONFIRMED on a confirmed sheet. Nothing here changes pay (part 2a). Audited.
         */
        post: operations["decideTimeSheetItems"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/decisions/{decision_id}": {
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
         * @description Needs `time.sheet.manage` covering the person. Ends the decision; the row is open again. 404 unknown, 409
         *     ALREADY_UNDONE, 409 SHEET_CONFIRMED, 403 OWN_RECORD. Audited.
         */
        delete: operations["undoTimeSheetDecision"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/employees": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description The people of the sheet in reach, by employee code, with their totals and state. Same access as `getTimeSheet`. */
        get: operations["listTimeSheetEmployees"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * @description Needs `time.sheet.manage` covering the person. Leaves him out of the sheet with a reason (again: the new reason
         *     replaces the old one). 404 when he is not on the sheet, 409 SHEET_CONFIRMED, 403 OWN_RECORD. Audited.
         */
        put: operations["excludeFromTimeSheet"];
        post?: never;
        /**
         * @description Needs `time.sheet.manage` covering the person. Takes him back into the sheet. 404 when he is not left out, 409
         *     SHEET_CONFIRMED, 403 OWN_RECORD. Audited.
         */
        delete: operations["includeInTimeSheet"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/history": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** @description Needs `time.sheet.manage`. Every confirmation, reopening and team review of the sheet, newest first. */
        get: operations["getTimeSheetHistory"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/items": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description The exceptions of the sheet (group DECIDE) and the days settled by company policy (group POLICY). Without
         *     `state`: the OPEN rows of group DECIDE, and every row of group POLICY. People left out of the sheet have no rows.
         *     Same access as `getTimeSheet`. Differences of earlier months get their own operations (part 2b).
         */
        get: operations["listTimeSheetItems"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/opinions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description Needs `time.sheet.review` covering the person. The manager's answer on an absence (DID_NOT_ATTEND,
         *     WORKED_OR_EXCUSED) or on overtime (ASSIGNED, NOT_ASSIGNED) of one day; a second answer replaces the first. It is
         *     evidence for HR and decides nothing. 409 NOT_APPLICABLE when the day has no such row, 409 SHEET_CONFIRMED, 403
         *     OWN_RECORD, 404 when the person is not on the sheet. Audited.
         */
        post: operations["giveTimeSheetOpinion"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/pdf": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description Needs `time.sheet.manage`; only the people in reach. One row a person, then the decisions with their reasons and the
         *     signature lines. An open sheet says on every page, in words, that it is a draft. The filters are printed on the sheet.
         *     400 `org_unit_id` TOO_MANY_ROWS when it is too long for one file. Audited.
         */
        get: operations["downloadTimeSheetPdf"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/reopen": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description Needs `time.sheet.confirm` covering every person on the sheet. The decisions stay, the confirmed version stays in the
         *     history, and the differences that still wait are closed, because the days count in the sheet again. 409 `month`
         *     NOT_CONFIRMED; 409 `month` PAYROLL_SENT when the pay run of the month was sent for approval, approved or locked; 409
         *     `differences` DIFFERENCE_SETTLED when a difference of this sheet was already added to a later salary or settled outside
         *     payroll (the same money would count twice); 409 `month` PAYROLL_BUSY while the pay run is being processed (try again).
         *     Audited without the reason.
         */
        post: operations["reopenTimeSheet"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/team-review": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * @description Needs `time.sheet.review`. The caller says that he reviewed his team; HR sees the time. It never blocks HR and may
         *     be repeated (the last time counts). 403 when the caller reaches nobody on the sheet, 409 SHEET_CONFIRMED. Audited.
         */
        post: operations["reviewTimeSheetTeam"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/sheets/{legal_entity_id}/{month}/xlsx": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description Needs `time.sheet.manage`; only the people in reach. Sheets: information (with the filters), people, decisions,
         *     differences. Text is never read as a formula. 400 `org_unit_id` TOO_MANY_ROWS. Audited.
         */
        get: operations["downloadTimeSheetXlsx"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/shift-assignments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listShiftAssignments"];
        put?: never;
        /** @description 409 `from` SHEET_CONFIRMED when the attendance sheet of a changed day is confirmed (T-0149). */
        post: operations["createShiftAssignment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/shift-assignments/{assignment_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /** @description 409 `from` SHEET_CONFIRMED when the attendance sheet of a changed day is confirmed (T-0149). */
        delete: operations["deleteShiftAssignment"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/shifts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listShifts"];
        put?: never;
        post: operations["createShift"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/time/shifts/{shift_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** @description Turning a shift on again: 409 `from` SHEET_CONFIRMED when people follow it on a day since it was turned off and the attendance sheet of that day is confirmed (T-0149). */
        put: operations["updateShift"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/absences": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listTodayAbsences"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/alerts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listTodayAlerts"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/alerts/{alert_id}/dismiss": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Dismisses (and reads) the alert for you only. 404 unknown alert, 403 outside your scope. Idempotent. */
        post: operations["dismissTodayAlert"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/alerts/{alert_id}/read": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** @description Marks the alert read for you only. 404 unknown alert, 403 outside your scope. Idempotent. */
        post: operations["markTodayAlertRead"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/contracts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listTodayContracts"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/documents": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listTodayDocuments"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/headcount": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["getTodayHeadcount"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/people-events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["listTodayPeopleEvents"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/v1/today/summary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * @description Needs `today.board.read` (owner, hr_admin, hr_officer, manager). Counts only the employees your grant
         *     covers (company-wide, legal entity, org unit, your team, yourself). "This week" = the company week
         *     (setting `work.week_start`) that contains today (Asia/Riyadh).
         */
        get: operations["getTodaySummary"];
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
        /** @description An employee on approved leave. */
        AbsenceItem: {
            employee: components["schemas"]["EmployeeRef"];
            end_date: components["schemas"]["CivilDate"];
            /** Format: uuid */
            leave_request_id: string;
            leave_type_code: string;
            start_date: components["schemas"]["CivilDate"];
        };
        Absences: {
            as_of: components["schemas"]["CivilDate"];
            /** @description Leave that covers at least one day of this week (today's included). */
            this_week: components["schemas"]["AbsenceItem"][];
            /** @description Leave that covers today. */
            today: components["schemas"]["AbsenceItem"][];
            week_end: components["schemas"]["CivilDate"];
            week_start: components["schemas"]["CivilDate"];
        };
        /**
         * @description How the receipt was acknowledged.
         * @enum {string}
         */
        AcknowledgedVia: "EMPLOYEE" | "SIGNED_FORM";
        /** @description The employee confirms the receipt. */
        AcknowledgeInput: {
            /**
             * Format: uuid
             * @description The undertaking he read and accepts (`GET /v1/custody/undertaking`): the one in force.
             */
            undertaking_id?: string | null;
        };
        /**
         * @description USER = a signed-in user · SYSTEM = a background job · PLATFORM = a platform administrator.
         * @enum {string}
         */
        ActorKind: "USER" | "SYSTEM" | "PLATFORM";
        /** @description Who is told after the final decision (the requester always is). In-app notices carry the type and the request only, never answers. */
        AfterApproval: {
            /** @description The subject's direct manager. */
            notify_manager_on_approve?: boolean;
            /** @description Up to 20 specific people (memberships), told on approval. */
            notify_membership_ids?: string[];
            /** @description Up to 10 role codes; their members company-wide are told on approval. */
            notify_role_codes?: string[];
            notify_subject_on_approve?: boolean;
            notify_subject_on_reject?: boolean;
        };
        Alert: {
            created_at: components["schemas"]["Timestamp"];
            /**
             * Format: int32
             * @description Days from today (Asia/Riyadh) to `due_date`; negative = passed.
             */
            days_left: number;
            /** @description DOCUMENT_EXPIRING: the document type code (`IQAMA`, `PASSPORT`, …); null otherwise. */
            detail_code: string | null;
            due_date: components["schemas"]["CivilDate"];
            /** @description The employee the alert is about (null: an overdue approval about someone who is not an employee). */
            employee: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["AlertKind"];
            /** @description You have opened it. */
            read: boolean;
            /**
             * Format: uuid
             * @description The identity document, contract or approval request the alert is about.
             */
            subject_id: string;
            /**
             * Format: int32
             * @description The bucket reached: 90 / 60 / 30 / 7 days before the date, 0 = the date has passed.
             */
            threshold_days: number;
        };
        /**
         * @description What an alert is about.
         * @enum {string}
         */
        AlertKind: "DOCUMENT_EXPIRING" | "CONTRACT_ENDING" | "PROBATION_ENDING" | "APPROVAL_OVERDUE";
        AlertPage: {
            items: components["schemas"]["Alert"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description Proactive alerts of the daily scan (05:00 Saudi time). In-app only (no e-mail, no SMS). */
        AlertSettings: {
            /**
             * Format: int32
             * @description Remind the approvers when a request still waits this many days after it was submitted (1–90; default 3).
             */
            approval_pending_days: number;
            /**
             * Format: int32
             * @description Alert when a custody handover is still not acknowledged this many days later (1–90; default 3).
             */
            custody_ack_days: number;
            /** @description Daily-scan alert kinds switched off (default none): DOCUMENT_EXPIRING, CONTRACT_ENDING, PROBATION_ENDING, CUSTODY_UNACKNOWLEDGED, APPROVAL_PENDING_LONG. BANK_ACCOUNT_CHANGED is never switchable (422 NOT_SWITCHABLE); personal event kinds neither (422 INVALID_VALUE). Omitted = none. */
            disabled_kinds?: components["schemas"]["NotificationKind"][];
            /** @description Days before an expiry / contract end / probation end at which HR and the direct manager are alerted (1–5 distinct values, each 1–365; default 60, 30, 7). An alert also comes on the date itself. */
            lead_days: number[];
        };
        /** @description Requests waiting for you (your approvals inbox) and how many are past their step due time. */
        ApprovalCounts: {
            /** Format: int64 */
            overdue_for_me: number;
            /** Format: int64 */
            pending_for_me: number;
        };
        /** @description A request (summary). */
        ApprovalRequest: {
            /**
             * Format: int32
             * @description Send it back with a decision (stale-decision guard).
             */
            activation: number;
            /** @description The assigned person's employee record; null when a role is assigned or he has none. */
            assignee: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            assignee_membership_id: string | null;
            assignee_role_code: string | null;
            /** Format: uuid */
            chain_id: string;
            /** Format: int32 */
            chain_version: number;
            /**
             * Format: int32
             * @description The active step (1-based) while IN_APPROVAL.
             */
            current_step: number | null;
            decided_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            entity_ref: string | null;
            /**
             * @description Flat facts by request type (codes, whole numbers, money in halalas). `payroll_run`: month, legal_entity_name_ar,
             *     legal_entity_name_en, employee_count, gross_total, deduction_total, net_total; requests sent before T-0185 have no
             *     legal entity, gross or deductions.
             */
            facts: Record<string, never>;
            /**
             * Format: int32
             * @description The form version the request was submitted with (T-0147); null when the type has no form.
             */
            form_version: number | null;
            /** Format: uuid */
            id: string;
            request_type_code: string;
            /** Format: uuid */
            request_type_id: string;
            /**
             * @description The requester's employee record (T-0140): display names and employee code only, returned to
             *     whoever may see the request. Null when the user has no employee record.
             */
            requester: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            requester_membership_id: string;
            /** Format: int32 */
            round: number;
            status: components["schemas"]["RequestStatus"];
            step_due_at: components["schemas"]["Timestamp"] | null;
            /** @description The employee the request is about; null when the subject is not an employee. */
            subject: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            subject_ref: string;
            submitted_at: components["schemas"]["Timestamp"];
        };
        /** @description A custody asset. */
        Asset: {
            asset_code: string;
            assigned_on: components["schemas"]["CivilDate"] | null;
            category: components["schemas"]["AssetCategory"];
            created_at: components["schemas"]["Timestamp"];
            /**
             * Format: uuid
             * @description The OPEN assignment while ASSIGNED.
             */
            current_assignment_id: string | null;
            /** Format: uuid */
            current_employee_id: string | null;
            custody_type?: components["schemas"]["AssetTypeRef"] | null;
            /** Format: uuid */
            id: string;
            name: string;
            note: string | null;
            retired_at: components["schemas"]["Timestamp"] | null;
            serial_number: string | null;
            state?: components["schemas"]["AssetState"];
            /** @description Coarse; `state` says whether a RETIRED item is in maintenance, lost or written off. */
            status: components["schemas"]["AssetStatus"];
            updated_at: components["schemas"]["Timestamp"];
            value: components["schemas"]["Money"] | null;
        };
        /** @enum {string} */
        AssetCategory: "LAPTOP" | "PHONE" | "VEHICLE" | "ACCESS_CARD" | "SIM_CARD" | "KEY" | "TOOL" | "UNIFORM" | "OTHER";
        /** @description A new asset. */
        AssetInput: {
            /** @description The company's tag / inventory number, 1–40 characters, unique. */
            asset_code: string;
            category: components["schemas"]["AssetCategory"];
            /** @description 1–200 characters, e.g. "Dell Latitude 5440". */
            name: string;
            /** @description Up to 500 characters. */
            note?: string | null;
            /** @description Up to 100 characters. */
            serial_number?: string | null;
            /**
             * Format: uuid
             * @description A company type of the same category; omit for the built-in type of the category.
             */
            type_id?: string | null;
            value?: components["schemas"]["Money"] | null;
        };
        /**
         * @description What the number of an item (`serial_number`) is.
         * @enum {string}
         */
        AssetNumberKind: "SERIAL" | "PLATE" | "IMEI" | "CARD_NUMBER" | "NONE";
        AssetPage: {
            items: components["schemas"]["Asset"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description Where an asset is now (T-0154).
         * @enum {string}
         */
        AssetState: "AVAILABLE" | "ASSIGNED" | "MAINTENANCE" | "LOST" | "RETIRED";
        /** @enum {string} */
        AssetStatus: "AVAILABLE" | "ASSIGNED" | "RETIRED";
        /** @description The type of an asset, with what its number is. */
        AssetTypeRef: {
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
            number_kind: components["schemas"]["AssetNumberKind"];
        };
        /** @description The editable details of an asset (full replacement; the code and the status do not change here). */
        AssetUpdate: {
            category: components["schemas"]["AssetCategory"];
            name: string;
            note?: string | null;
            serial_number?: string | null;
            /**
             * Format: uuid
             * @description A company type of the same category; omit to keep the type (or, with another category, for the built-in type of that category).
             */
            type_id?: string | null;
            value?: components["schemas"]["Money"] | null;
        };
        /** @description An asset handed to an employee. */
        Assignment: {
            /** @description What was handed over with the item. */
            accessories?: string[];
            /** @description Accessories that did not come back with it. */
            accessories_missing?: string[];
            /** @description The signed acknowledgement of receipt. */
            acknowledged: boolean;
            acknowledged_at: components["schemas"]["Timestamp"] | null;
            acknowledged_via: components["schemas"]["AcknowledgedVia"] | null;
            asset_code: string;
            /** Format: uuid */
            asset_id: string;
            asset_name: string;
            assigned_on: components["schemas"]["CivilDate"];
            category: components["schemas"]["AssetCategory"];
            condition_in: components["schemas"]["Condition"] | null;
            condition_out: components["schemas"]["Condition"];
            created_at: components["schemas"]["Timestamp"];
            custody_type?: components["schemas"]["AssetTypeRef"] | null;
            dispute?: components["schemas"]["CustodyDispute"] | null;
            /** Format: uuid */
            employee_id: string;
            expected_return_on?: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            id: string;
            note: string | null;
            /** @description OPEN after the expected day. */
            overdue?: boolean;
            /**
             * Format: uuid
             * @description The custody request this hand-over answers.
             */
            request_id?: string | null;
            return_note: string | null;
            returned_on: components["schemas"]["CivilDate"] | null;
            serial_number: string | null;
            /** @description Derived by the server. */
            stage?: components["schemas"]["CustodyStage"];
            status: components["schemas"]["AssignmentStatus"];
            /**
             * Format: uuid
             * @description The wording of the undertaking accepted with the receipt.
             */
            undertaking_id?: string | null;
            /** @description The undertaking must be accepted to confirm the receipt in the app. */
            undertaking_required?: boolean;
            value: components["schemas"]["Money"] | null;
        };
        /** @description Hand an asset to an employee. */
        AssignmentInput: {
            /** @description What goes with the item: at most 20 names of 1–60 characters. */
            accessories?: string[] | null;
            /** Format: uuid */
            asset_id: string;
            /** @description Today or up to a year back; not after today. */
            assigned_on: components["schemas"]["CivilDate"];
            /** @description The condition handed over (not LOST). */
            condition: components["schemas"]["Condition"];
            /** Format: uuid */
            employee_id: string;
            expected_return_on?: components["schemas"]["CivilDate"] | null;
            /** @description Up to 500 characters. */
            note?: string | null;
            /**
             * Format: uuid
             * @description The employee's APPROVED request for an item: it becomes COMPLETED.
             */
            request_id?: string | null;
            /** @description The employee signed the paper acknowledgement form (otherwise he acknowledges in the app). */
            signed_form?: boolean;
        };
        AssignmentPage: {
            items: components["schemas"]["Assignment"][];
            page: components["schemas"]["PageInfo"];
        };
        AssignmentPreview: {
            /** @description One entry per permission of the role, sorted by code. */
            counts: components["schemas"]["PreviewCount"][];
        };
        AssignmentScopeInput: {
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
            scope: components["schemas"]["ScopeKind"];
        };
        /** @enum {string} */
        AssignmentStatus: "OPEN" | "RETURNED" | "CANCELLED";
        AttendanceCorrection: {
            /**
             * Format: uuid
             * @description The approvals request (decide / cancel / history at `/v1/approvals/requests/{id}`).
             */
            approval_request_id: string | null;
            check_in_at: components["schemas"]["Timestamp"] | null;
            check_out_at: components["schemas"]["Timestamp"] | null;
            created_at: components["schemas"]["Timestamp"];
            decided_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            id: string;
            reason: string;
            /** Format: uuid */
            requested_by_membership_id: string | null;
            status: components["schemas"]["CorrectionStatus"];
            work_date: components["schemas"]["CivilDate"];
        };
        AttendanceCorrectionPage: {
            items: components["schemas"]["AttendanceCorrection"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description One computed day of one employee. */
        AttendanceDay: {
            check_in: components["schemas"]["Timestamp"] | null;
            check_out: components["schemas"]["Timestamp"] | null;
            /** @description An approved attendance correction changed this day. */
            corrected: boolean;
            date: components["schemas"]["CivilDate"];
            /**
             * Format: int64
             * @description Minutes before the shift end, counted in full once beyond the grace.
             */
            early_leave_minutes: number;
            /** @description T-0144: exempt from punching on this day (status NOT_SCHEDULED, never judged). */
            exempt?: boolean | null;
            /**
             * Format: int64
             * @description Minutes after the shift start, counted in full once beyond the grace.
             */
            late_minutes: number;
            /** @description ON_LEAVE: the leave type. */
            leave_type_code: string | null;
            /** @description PRESENT with only one of check-in / check-out. */
            missing_punch: boolean;
            /**
             * Format: int64
             * @description T-0144: work above the pattern's daily cap (flag).
             */
            over_cap_minutes?: number | null;
            /**
             * Format: int64
             * @description T-0144: approved-mode overtime minutes (pattern does not need a prior assignment).
             */
            overtime_minutes?: number | null;
            /**
             * Format: uuid
             * @description The shift that applied (null: none).
             */
            shift_id: string | null;
            /**
             * Format: int64
             * @description T-0144: scheduled minutes not worked - an OPEN day's missing hours, or a FIXED period missed on a present day. Always sent.
             */
            short_minutes?: number | null;
            status: components["schemas"]["DayStatus"];
            /**
             * Format: int64
             * @description T-0144: overtime minutes waiting for HR review (never paid automatically).
             */
            unapproved_overtime_minutes?: number | null;
            /** Format: int64 */
            worked_minutes: number;
        };
        AttendanceReport: {
            computed_to: components["schemas"]["CivilDate"] | null;
            from: components["schemas"]["CivilDate"];
            /** @description Employees employed in the period, by employee code. */
            items: components["schemas"]["AttendanceRow"][];
            to: components["schemas"]["CivilDate"];
            /** @description The sum of every row. */
            totals: components["schemas"]["AttendanceTotals"];
        };
        AttendanceRow: {
            employee: components["schemas"]["ReportEmployee"];
            totals: components["schemas"]["AttendanceTotals"];
        };
        /** @description The monthly summary of the employees in the caller's scope. */
        AttendanceSummary: {
            computed_to: components["schemas"]["CivilDate"] | null;
            from: components["schemas"]["CivilDate"];
            items: components["schemas"]["AttendanceSummaryItem"][];
            /** @description `YYYY-MM`. */
            month: string;
            page: components["schemas"]["PageInfo"];
        };
        /** @description One employee's totals of the month. */
        AttendanceSummaryItem: {
            /** Format: uuid */
            employee_id: string;
            totals: components["schemas"]["AttendanceTotals"];
        };
        /** @description The punches of today (Saudi time). */
        AttendanceToday: {
            date: components["schemas"]["CivilDate"];
            first_in: components["schemas"]["Timestamp"] | null;
            last_out: components["schemas"]["Timestamp"] | null;
            /** Format: int32 */
            punch_count: number;
        };
        /** @description Totals over a range of days. */
        AttendanceTotals: {
            /** Format: int64 */
            absent_days: number;
            /** Format: int64 */
            early_leave_days: number;
            /** Format: int64 */
            early_leave_minutes: number;
            /** Format: int64 */
            holiday_days: number;
            /** Format: int64 */
            late_days: number;
            /** Format: int64 */
            late_minutes: number;
            /** Format: int64 */
            leave_days: number;
            /** Format: int64 */
            missing_punch_days: number;
            /** Format: int64 */
            not_scheduled_days: number;
            /**
             * Format: int64
             * @description Overtime the work pattern accepts by itself (T-0149). Always sent.
             */
            overtime_minutes?: number;
            /** Format: int64 */
            present_days: number;
            /**
             * Format: int64
             * @description Scheduled work days (present + absent).
             */
            scheduled_days: number;
            /**
             * Format: int64
             * @description Scheduled minutes not worked (T-0149). Always sent.
             */
            short_minutes?: number;
            /**
             * Format: int64
             * @description Overtime waiting for a decision (T-0149). Always sent.
             */
            unapproved_overtime_minutes?: number;
            /** Format: int64 */
            weekend_days: number;
            /** Format: int64 */
            worked_minutes: number;
        };
        /**
         * @description Who may submit (D5): every non-empty rule must hold (AND), then `include` adds and `exclude` removes people.
         *     All empty = every active employee. Ids and codes only.
         */
        Audience: {
            /** @description Employees never allowed (≤ 200). */
            exclude?: string[];
            /** @description Employees always allowed, even when the rules exclude them (≤ 200). */
            include?: string[];
            /** @description The employee's legal entity is one of these (≤ 50). */
            legal_entity_ids?: string[];
            /**
             * Format: int32
             * @description At least this many full months since the hire date (1–600).
             */
            min_service_months?: number | null;
            /** @description The employee's org unit is one of these or below them (≤ 50). */
            org_unit_ids?: string[];
            /** @description The employee's user holds one of these roles (≤ 20). */
            role_codes?: string[];
        };
        AudiencePreview: {
            /** Format: int64 */
            count: number;
            /** @description Up to 20 employee ids. */
            sample: string[];
        };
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
            /**
             * @description The employee record of the acting user in this company (T-0140). Filled only for callers who
             *     also hold `platform.role.read`; null otherwise, for non-user actors and users without one.
             */
            actor_employee: null | components["schemas"]["EmployeeRef"];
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
            /**
             * @description For a role assignment change (`entity_type` = `membership_role`): the employee record of the
             *     user whose roles changed. Same visibility rule as `actor_employee`; null otherwise.
             */
            subject_employee: null | components["schemas"]["EmployeeRef"];
        };
        AuthResult: {
            authorize_url: string | null;
            csrf_token: string | null;
            result: components["schemas"]["AuthResultKind"];
            session: components["schemas"]["SessionView"] | null;
        };
        /** @enum {string} */
        AuthResultKind: "SIGNED_IN" | "REDIRECT";
        /** @description A request type the caller (or the subject) may submit now, with its published form. */
        AvailableType: {
            category: components["schemas"]["RequestCategory"];
            code: string;
            description_ar: string | null;
            description_en: string | null;
            /** @description The published fields (for a built-in type: its extra fields only). */
            fields: components["schemas"]["FormField"][];
            /** Format: int32 */
            form_version: number | null;
            /** Format: uuid */
            id: string;
            /** @description The submit limit refuses a new request now. */
            limit_reached: boolean;
            /** @description Built-in types are submitted through their module's screen. */
            module: string | null;
            name_ar: string;
            name_en: string;
            /** @description When the limit is "once every N days": the first day a new request is allowed. */
            next_allowed_on: components["schemas"]["CivilDate"] | null;
            submit_mode: components["schemas"]["SubmitMode"];
        };
        AvailableTypePage: {
            items: components["schemas"]["AvailableType"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description How the award applies to a termination type.
         * @enum {string}
         */
        AwardPolicy: "FULL" | "NONE" | "RESIGNATION_TIERS";
        /**
         * @description Add (or with a negative value, remove) days to an ACCRUAL balance — e.g. the opening balance
         *     carried over from the previous system.
         */
        BalanceAdjustmentInput: {
            /**
             * Format: int64
             * @description Hundredths of a day, not 0, at most ±36600.
             */
            days_x100: number;
            leave_type_code: string;
        };
        BalanceList: {
            as_of: components["schemas"]["CivilDate"];
            /** Format: uuid */
            employee_id: string;
            items: components["schemas"]["LeaveBalance"][];
        };
        /**
         * @description How a type's balance works.
         * @enum {string}
         */
        BalanceRule: "ACCRUAL" | "SICK_TIERS" | "NONE";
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
        CancelInput: {
            /** @description Up to 2000 characters. */
            comment?: string | null;
        };
        CancelLeaveInput: {
            /** @description Why, 10–300 characters. The employee can read it on the leave. */
            reason: string;
        };
        /** @description Cancel an approved loan that was not paid out. */
        CancelLoanInput: {
            /** @description 10–300 characters; stays under RLS, never logged. */
            reason: string;
        };
        /** @description An amount due this month that a legal cap moved to a later month (T-0125). */
        CarriedLine: {
            /**
             * Format: int64
             * @description Halalas, > 0.
             */
            amount: number;
            /**
             * @description The payslip line code it would have been: LOAN_INSTALLMENT, SALARY_ADVANCE,
             *     DISCIPLINARY_DEDUCTION, SUSPENSION_UNPAID, or DISCIPLINARY_REFUND (an addition owed to the
             *     employee, carried when he has no contract in the run).
             */
            code: string;
            /**
             * @description Which cap: ART_70_MONTHLY_PENALTY_CAP (penalties ≤ 5 days' wage a month) or
             *     ART_93_HALF_WAGE_CAP (deductions, the GOSI employee share included, ≤ half the wage due);
             *     OBJECTION_PENDING; NO_CONTRACT (T-0140: a refund owed to an employee without a contract in
             *     this run stays owed and is paid by the next run that covers him).
             */
            reason: components["schemas"]["CarryReason"];
        };
        /**
         * @description Why an amount was carried forward (a legal cap, an open objection, or no contract in the run).
         * @enum {string}
         */
        CarryReason: "ART_70_MONTHLY_PENALTY_CAP" | "ART_93_HALF_WAGE_CAP" | "OBJECTION_PENDING" | "NO_CONTRACT";
        Chain: {
            active: boolean;
            condition: Record<string, never> | null;
            created_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            id: string;
            name: string;
            /** Format: int32 */
            priority: number;
            /** Format: uuid */
            request_type_id: string;
            steps: components["schemas"]["StepSpec"][];
            updated_at: components["schemas"]["Timestamp"];
            /**
             * Format: int32
             * @description +1 on every change.
             */
            version: number;
        };
        /** @description A chain (create and full replace). */
        ChainInput: {
            active: boolean;
            /** @description Safe condition (`all` / `any` / `{field, op, value}`); null = matches everything (fallback). */
            condition?: Record<string, never> | null;
            /** @description 1–200 characters. */
            name: string;
            /**
             * Format: int32
             * @description 0–10000; higher wins; unique among the active chains of the type.
             */
            priority: number;
            /** @description 1–20 ordered steps. */
            steps: components["schemas"]["StepSpec"][];
        };
        /** @description The chains of one request type (bounded: always one page), highest priority first. */
        ChainPage: {
            items: components["schemas"]["Chain"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description PASS; FAIL blocks the request; WARN informs only.
         * @enum {string}
         */
        CheckOutcome: "PASS" | "FAIL" | "WARN";
        /** @enum {string} */
        ChoiceDisplay: "LIST" | "RADIO";
        /**
         * Format: date
         * @description Gregorian calendar date, YYYY-MM-DD, no time or zone.
         * @example 2027-03-01
         */
        CivilDate: string;
        /** @description The clearance of one employee. */
        Clearance: {
            /** @description No outstanding custody: the employee may be cleared. */
            cleared: boolean;
            /** Format: uuid */
            employee_id: string;
            /** @description The OPEN assignments, oldest first. */
            outstanding: components["schemas"]["Assignment"][];
            /** @description Sum of the book values of the outstanding items (items without a value count 0). */
            outstanding_value: components["schemas"]["Money"];
        };
        /** @description HR closes an approved early-payment request that was not paid. */
        CloseLoanChangeInput: {
            /** @description 10–300 characters; the employee sees it on his loan. Never logged. */
            reason: string;
        };
        /** @description A name HR typed once and the company remembers. */
        CompanyEntryName: {
            /** @description Its line code: never changes, also when the name does. */
            code: string;
            created_at: components["schemas"]["Timestamp"];
            /**
             * Format: int64
             * @description Entries in all runs that carry it.
             */
            entry_count: number;
            kind: components["schemas"]["EntryKind"];
            /** @description The newest payroll month with such an entry (`YYYY-MM`). Null: none. */
            last_month: string | null;
            name_ar: string;
            /** @description Null: no English name, the Arabic one is shown. */
            name_en: string | null;
            stopped_at: components["schemas"]["Timestamp"] | null;
        };
        CompanyEntryNameList: {
            /** @description Additions, then deductions, by Arabic name; the stopped ones too. */
            items: components["schemas"]["CompanyEntryName"][];
        };
        /** @description What changes; a field that is not sent stays as it is. */
        CompanyEntryNamePatch: {
            /** @description The new name, with the limits of `name_ar` of a new entry. */
            name_ar?: string | null;
            /** @description The new English name; an empty text removes it. */
            name_en?: string | null;
            /** @description true: stop using it; false: use it again. */
            stopped?: boolean | null;
        };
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
        /** @enum {string} */
        ComparisonChange: "NEW" | "REMOVED" | "CHANGED" | "SAME";
        /** @description One employee in the comparison. */
        ComparisonItem: {
            change: components["schemas"]["ComparisonChange"];
            /** @description The line codes whose amount differs, sorted. */
            changed_codes: string[];
            current_gross: components["schemas"]["Money"] | null;
            current_net: components["schemas"]["Money"] | null;
            employee_code: string;
            /** Format: uuid */
            employee_id: string;
            /** @description current − previous (a missing side counts 0). */
            net_difference: components["schemas"]["Money"];
            previous_gross: components["schemas"]["Money"] | null;
            previous_net: components["schemas"]["Money"] | null;
        };
        /**
         * @description How a completed loan was closed.
         * @enum {string}
         */
        CompletedVia: "PAYROLL" | "EARLY_SETTLEMENT" | "EOS";
        /** @description One pay component (payslip line code) over the payslips counted. */
        ComponentTotal: {
            amount: components["schemas"]["Money"];
            code: string;
            /**
             * Format: int64
             * @description Payslips with this line.
             */
            employee_count: number;
            kind: components["schemas"]["LineKind"];
            /**
             * @description The printed name of the code: free name of an entry, system line, company component (newest
             *     name), entry type, else the code made readable. Always sent. Two codes may carry the same name.
             */
            name_ar?: string;
            /** @description As `name_ar`, in English. Always sent. */
            name_en?: string;
        };
        /** @enum {string} */
        Condition: "NEW" | "GOOD" | "FAIR" | "POOR" | "DAMAGED" | "LOST";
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
        /** @description The contract components in force today. */
        ContractComponents: {
            basic_salary: components["schemas"]["Money"];
            /** Format: uuid */
            contract_id: string;
            housing_allowance: components["schemas"]["Money"];
            other_allowances: components["schemas"]["Money"];
            /** Format: int32 */
            weekly_hours: number;
        };
        /** @description The end of a fixed-term contract or of a probation period, of the employee's LATEST contract. */
        ContractDate: {
            /** Format: uuid */
            contract_id: string;
            date: components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description Days from today (Asia/Riyadh); negative = already passed.
             */
            days_left: number;
            employee: components["schemas"]["EmployeeRef"];
            kind: components["schemas"]["ContractDateKind"];
        };
        /** @enum {string} */
        ContractDateKind: "CONTRACT_END" | "PROBATION_END";
        ContractDateList: {
            items: components["schemas"]["ContractDate"][];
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
        ContractRow: {
            /** Format: uuid */
            contract_id: string;
            date: components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description Negative = already passed.
             */
            days_left: number;
            employee: components["schemas"]["ReportEmployee"];
            kind: components["schemas"]["ContractDateKind"];
        };
        /** @enum {string} */
        ContractType: "FIXED" | "INDEFINITE";
        /** @description The payout record as it should have been (the amount is the loan's and cannot be corrected). */
        CorrectDisbursementInput: {
            /**
             * Format: int32
             * @description How many `corrections` the caller saw, 0 when there were none (409 STALE otherwise).
             */
            corrections_seen: number;
            method: components["schemas"]["PayoutMethod"];
            /** @description Not in the future, not before the approval date. */
            paid_on: components["schemas"]["CivilDate"];
            /** @description 10–300 characters; the employee sees it on his loan. Never logged. */
            reason: string;
            /** @description Up to 60 characters; required for a bank transfer. */
            reference?: string | null;
        };
        /** @description A new correction. */
        CorrectionInput: {
            check_in_at?: components["schemas"]["Timestamp"] | null;
            check_out_at?: components["schemas"]["Timestamp"] | null;
            /**
             * Format: uuid
             * @description The employee; omit for yourself (your user must be linked to an employee).
             */
            employee_id?: string | null;
            /** @description 1–500 characters. */
            reason: string;
            /** @description The day to correct (not in the future). */
            work_date: components["schemas"]["CivilDate"];
        };
        /** @enum {string} */
        CorrectionStatus: "PENDING" | "APPROVED" | "REJECTED" | "CANCELLED";
        /** @description One custody item charged to the employee. */
        CustodyCharge: {
            /** @description Halalas, 1 – 100 000 000 000. */
            amount: components["schemas"]["Money"];
            /**
             * Format: uuid
             * @description An un-returned assignment of the settlement's employee.
             */
            assignment_id: string;
        };
        /** @description HR corrects a disputed hand-over and asks the employee to confirm again. */
        CustodyCorrectionInput: {
            /** @description What was really handed over with the item. */
            accessories: string[];
            /** @description The condition handed over (not LOST). */
            condition: components["schemas"]["Condition"];
        };
        /** @description The employee's last objection to a hand-over. */
        CustodyDispute: {
            disputed_at: components["schemas"]["Timestamp"];
            note: string | null;
            reason: components["schemas"]["CustodyDisputeReason"];
            resolved_at: components["schemas"]["Timestamp"] | null;
        };
        /** @description The employee reports a problem with a hand-over instead of confirming it. */
        CustodyDisputeInput: {
            /** @description Up to 300 characters. */
            note?: string | null;
            reason: components["schemas"]["CustodyDisputeReason"];
        };
        /**
         * @description Why the employee does not confirm the receipt.
         * @enum {string}
         */
        CustodyDisputeReason: "NOT_RECEIVED" | "CONDITION_DIFFERS" | "MISSING_ACCESSORIES" | "OTHER";
        /** @description A new expected return of an item that is with the employee. */
        CustodyExpectedReturnInput: {
            expected_return_on?: components["schemas"]["CivilDate"] | null;
        };
        /** @description One un-returned custody item of the employee on the settlement (T-0125). */
        CustodyItem: {
            asset_code: string;
            /** Format: uuid */
            asset_id: string;
            assigned_on: components["schemas"]["CivilDate"];
            /**
             * Format: uuid
             * @description The custody assignment (`/v1/custody/assignments/{id}`).
             */
            assignment_id: string;
            /** @description The asset's book value (0 when unknown): a hint for HR, never charged automatically. */
            book_value: components["schemas"]["Money"];
            /** @description `LAPTOP`, `VEHICLE` … */
            category: string;
            charge: components["schemas"]["Money"] | null;
        };
        /** @description Where an asset goes: to maintenance, or back into stock. */
        CustodyMaintenanceInput: {
            /** @description `true` = an item in stock goes to maintenance; `false` = back in stock (repaired, or a lost item that was found). */
            in_maintenance: boolean;
        };
        /** @description A custody request. */
        CustodyRequest: {
            /**
             * Format: uuid
             * @description ISSUE: the approval request that decides it.
             */
            approval_request_id: string | null;
            /** @description RETURN: the item. */
            asset_code: string | null;
            /** @description RETURN: the item. */
            asset_name: string | null;
            /**
             * Format: uuid
             * @description RETURN: the assignment to give back.
             */
            assignment_id: string | null;
            created_at: components["schemas"]["Timestamp"];
            custody_type: components["schemas"]["AssetTypeRef"] | null;
            decided_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            employee_id: string;
            expected_return_on: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["CustodyRequestKind"];
            reason: string | null;
            status: components["schemas"]["CustodyRequestStatus"];
            /** @description ISSUE: needed from; RETURN: the proposed day. */
            wanted_on: components["schemas"]["CivilDate"];
        };
        /** @description Ask for an item, or to give one back (for oneself). */
        CustodyRequestInput: {
            /**
             * Format: uuid
             * @description RETURN (required): an OPEN assignment of one's own.
             */
            assignment_id?: string | null;
            expected_return_on?: components["schemas"]["CivilDate"] | null;
            kind: components["schemas"]["CustodyRequestKind"];
            /** @description Up to 300 characters. */
            reason?: string | null;
            /**
             * Format: uuid
             * @description ISSUE (required): an active type.
             */
            type_id?: string | null;
            /** @description Today or later, at most a year ahead. */
            wanted_on: components["schemas"]["CivilDate"];
        };
        /**
         * @description What the employee asks for.
         * @enum {string}
         */
        CustodyRequestKind: "ISSUE" | "RETURN";
        CustodyRequestPage: {
            items: components["schemas"]["CustodyRequest"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @enum {string} */
        CustodyRequestStatus: "PENDING" | "APPROVED" | "REJECTED" | "CANCELLED" | "COMPLETED";
        /**
         * @description Where an assignment stands today (spec 13 §10), derived by the server.
         * @enum {string}
         */
        CustodyStage: "AWAITING_RECEIPT" | "DISPUTED" | "HELD" | "RETURN_DUE" | "RETURNED" | "CANCELLED";
        /** @description What waits in the company's custody today. */
        CustodySummary: {
            /**
             * Format: int64
             * @description Hand-overs the employee has not confirmed.
             */
            awaiting_receipt: number;
            /**
             * Format: int64
             * @description Hand-overs the employee disputes.
             */
            disputed: number;
            /**
             * Format: int64
             * @description Items with employees (OPEN assignments).
             */
            open: number;
            /**
             * Format: int64
             * @description Items not back after their expected day.
             */
            overdue: number;
            /**
             * Format: int64
             * @description Requests to give an item back that wait for the collection.
             */
            requests_to_collect: number;
            /**
             * Format: int64
             * @description Approved requests for an item that wait for the hand-over.
             */
            requests_to_hand_over: number;
        };
        /** @description Both sides of a transfer. */
        CustodyTransfer: {
            /** @description The new employee's OPEN assignment, waiting for his confirmation. */
            opened: components["schemas"]["Assignment"];
            /** @description The first employee's assignment, now RETURNED. */
            returned: components["schemas"]["Assignment"];
        };
        /** @description Move an item to another employee in one step. */
        CustodyTransferInput: {
            /** @description Accessories the first employee did not give back; the others go on with the item. */
            accessories_missing?: string[] | null;
            /** @description The condition now (not DAMAGED or LOST: record a return instead). */
            condition: components["schemas"]["Condition"];
            expected_return_on?: components["schemas"]["CivilDate"] | null;
            /** @description Up to 500 characters, kept on both sides. */
            note?: string | null;
            /** Format: uuid */
            to_employee_id: string;
            /** @description On or after the assignment date, not after today. */
            transferred_on: components["schemas"]["CivilDate"];
        };
        /** @description A type of custody item. */
        CustodyType: {
            /** @description What normally goes with the item (a checklist for the hand-over). */
            accessories: string[];
            /** @description `false` = archived: no new item or request uses it, existing items keep it. */
            active: boolean;
            /** @description One of the 9 built-in types: it can be renamed and archived like any other. */
            built_in: boolean;
            /** @description The built-in category the type belongs to (it never changes). */
            category: components["schemas"]["AssetCategory"];
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
            number_kind: components["schemas"]["AssetNumberKind"];
            /**
             * Format: int32
             * @description Normal time with the employee in months: the form proposes the return date from it.
             */
            return_months: number | null;
            /** @description The employee can only confirm the receipt together with the undertaking. */
            undertaking_required: boolean;
            updated_at: components["schemas"]["Timestamp"];
        };
        /** @description A new type of custody item. */
        CustodyTypeInput: {
            /** @description At most 20 names of 1–60 characters, without repeats. */
            accessories?: string[];
            category: components["schemas"]["AssetCategory"];
            /** @description 1–100 characters, unique in the company. */
            name_ar: string;
            /** @description 1–100 characters. */
            name_en: string;
            number_kind: components["schemas"]["AssetNumberKind"];
            /**
             * Format: int32
             * @description 1–120.
             */
            return_months?: number | null;
            undertaking_required?: boolean;
        };
        CustodyTypeList: {
            items: components["schemas"]["CustodyType"][];
        };
        /** @description The editable fields of a type (full replacement). */
        CustodyTypeUpdate: {
            /** @description At most 20 names of 1–60 characters, without repeats. */
            accessories: string[];
            /** @description `false` archives the type. */
            active: boolean;
            /** @description 1–100 characters, unique in the company. */
            name_ar: string;
            /** @description 1–100 characters. */
            name_en: string;
            number_kind: components["schemas"]["AssetNumberKind"];
            /**
             * Format: int32
             * @description 1–120.
             */
            return_months?: number | null;
            undertaking_required: boolean;
        };
        /** @description One wording of the custody undertaking. */
        CustodyUndertaking: {
            created_at: components["schemas"]["Timestamp"];
            /**
             * Format: uuid
             * @description What an acknowledgement points at.
             */
            id: string;
            text_ar: string;
            text_en: string;
            /** Format: int32 */
            version: number;
        };
        /** @description A new wording of the undertaking. */
        CustodyUndertakingInput: {
            /** @description 10–2000 characters. */
            text_ar: string;
            /** @description 10–2000 characters. */
            text_en: string;
        };
        CustomPeriodInput: {
            end_time: string;
            start_time: string;
            /** Format: int32 */
            unpaid_break_minutes?: number | null;
        };
        /**
         * @description Which days of a leave count.
         * @enum {string}
         */
        DayCount: "CALENDAR" | "WORKING";
        /** @description How many days a leave of a type counts. */
        DayCountResult: {
            /** Format: int64 */
            calendar_days: number;
            day_count: components["schemas"]["DayCount"];
            /**
             * Format: int64
             * @description The days this type counts (calendar or working days).
             */
            days: number;
            leave_type_code: string;
            /** Format: int64 */
            working_days: number;
        };
        /** @enum {string} */
        DayStatus: "PRESENT" | "ABSENT" | "ON_LEAVE" | "WEEKEND" | "HOLIDAY" | "NOT_SCHEDULED" | "NOT_EMPLOYED";
        /** @description Body of deactivate. */
        DeactivateInput: {
            /** @description Last working day (not before the hire date). */
            end_date: components["schemas"]["CivilDate"];
            /** @description Optional reason, 1–200 characters (kept in the employment history). */
            reason?: string | null;
        };
        /**
         * @description A step decision.
         * @enum {string}
         */
        Decision: "APPROVE" | "REJECT" | "RETURN";
        DecisionInput: {
            /**
             * Format: int32
             * @description The request's `activation` the decider saw; a different current value → 409.
             */
            activation: number;
            /** @description Up to 2000 characters. */
            comment?: string | null;
            decision: components["schemas"]["Decision"];
        };
        /**
         * @description Where the money of the penalty stands.
         * @enum {string}
         */
        DeductionStatus: "NONE" | "PENDING" | "SCHEDULED" | "IN_PAYROLL" | "DEDUCTED" | "CANCELLED" | "ON_HOLD";
        Delegation: {
            created_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            created_by_membership_id: string;
            ends_on: components["schemas"]["CivilDate"];
            /** @description The delegating person's employee record (T-0140); null when none. */
            from_employee: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            from_membership_id: string;
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            request_type_id: string | null;
            revoked_at: components["schemas"]["Timestamp"] | null;
            starts_on: components["schemas"]["CivilDate"];
            /** @description The delegate's employee record (T-0140); null when none. */
            to_employee: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            to_membership_id: string;
        };
        DelegationInput: {
            /** @description Inclusive; at most 366 days after `starts_on`. */
            ends_on: components["schemas"]["CivilDate"];
            /**
             * Format: uuid
             * @description Whose approvals are delegated; omit for yourself (anyone else needs
             *     `approvals.delegation.manage`).
             */
            from_membership_id?: string | null;
            /**
             * Format: uuid
             * @description Omit for every request type.
             */
            request_type_id?: string | null;
            starts_on: components["schemas"]["CivilDate"];
            /** Format: uuid */
            to_membership_id: string;
        };
        DelegationPage: {
            items: components["schemas"]["Delegation"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description A dependant (decrypted for the reader). */
        Dependant: {
            birth_date: null | components["schemas"]["RecordedDate"];
            /** Format: uuid */
            id: string;
            identity_number: string | null;
            name: string;
            purposes: components["schemas"]["DependantPurpose"][];
            relationship: components["schemas"]["DependantRelationship"];
        };
        /** @description The writable fields of a dependant (create and full replace). */
        DependantInput: {
            /** @description Not in the future. */
            birth_date?: null | components["schemas"]["RecordedDate"];
            /** @description National ID, iqama or passport number, 1–30 letters, digits or `-`. */
            identity_number?: string | null;
            /** @description 1–200 characters. */
            name: string;
            /** @description Why this person's data is kept, at least one. */
            purposes: components["schemas"]["DependantPurpose"][];
            relationship: components["schemas"]["DependantRelationship"];
        };
        /** @description An employee's dependants in the order they were added. */
        DependantList: {
            items: components["schemas"]["Dependant"][];
        };
        /**
         * @description Why the company keeps the data of a dependant.
         * @enum {string}
         */
        DependantPurpose: "MEDICAL_INSURANCE" | "TRAVEL_TICKET" | "RESIDENCE_FEES";
        /** @enum {string} */
        DependantRelationship: "HUSBAND" | "WIFE" | "SON" | "DAUGHTER" | "FATHER" | "MOTHER" | "OTHER";
        /** @description The payment made to the employee outside the system. */
        DisburseInput: {
            method: components["schemas"]["PayoutMethod"];
            /** @description Up to 300 characters. */
            note?: string | null;
            /** @description Not in the future, not before the approval date. */
            paid_on: components["schemas"]["CivilDate"];
            /** @description Up to 60 characters; required for a bank transfer. */
            reference?: string | null;
        };
        DisciplineReport: {
            approved_deductions: components["schemas"]["Money"];
            /** @description Key = the penalty kind. */
            by_penalty_kind: components["schemas"]["GroupCount"][];
            /** @description Key = PENDING_APPROVAL / APPROVED / REJECTED / CANCELLED. */
            by_status: components["schemas"]["GroupCount"][];
            /** @description Most frequent first. */
            by_violation_type: components["schemas"]["ViolationTypeTotal"][];
            from: components["schemas"]["CivilDate"];
            /** @description Employees with at least one violation, by employee code. */
            items: components["schemas"]["DisciplineRow"][];
            to: components["schemas"]["CivilDate"];
            /** Format: int64 */
            total: number;
        };
        DisciplineRow: {
            /** Format: int64 */
            approved: number;
            approved_deductions: components["schemas"]["Money"];
            employee: components["schemas"]["ReportEmployee"];
            /** Format: int64 */
            pending: number;
            /** Format: int64 */
            violations: number;
        };
        /** @description Expiring identity documents by window. The windows are cumulative and exclude expired ones. */
        DocumentCounts: {
            /** @description Documents per type (expired + expiring within 90 days). */
            by_type: components["schemas"]["DocumentTypeCount"][];
            /** Format: int64 */
            expired: number;
            /** Format: int64 */
            within_30_days: number;
            /** Format: int64 */
            within_60_days: number;
            /** Format: int64 */
            within_90_days: number;
        };
        /** @description The employee block of the settlement document. */
        DocumentEmployee: {
            employee_code: string;
            full_name_ar: string;
            full_name_en: string;
            hire_date: components["schemas"]["CivilDate"];
        };
        /** @description The legal entity block of the settlement document. */
        DocumentEntity: {
            name_ar: string;
            name_en: string;
        };
        DocumentRow: {
            /**
             * Format: int32
             * @description Negative = already expired.
             */
            days_left: number;
            /** Format: uuid */
            document_id: string;
            document_type: components["schemas"]["DocumentType"];
            employee: components["schemas"]["ReportEmployee"];
            expiry_date: components["schemas"]["RecordedDate"];
        };
        /** @enum {string} */
        DocumentType: "NATIONAL_ID" | "IQAMA" | "PASSPORT" | "BORDER_NUMBER" | "WORK_PERMIT" | "DRIVING_LICENSE" | "HEALTH_CERTIFICATE" | "OTHER";
        DocumentTypeCount: {
            /** Format: int64 */
            count: number;
            document_type: components["schemas"]["DocumentType"];
        };
        DryRun: {
            /** @description What a submit with these answers would refuse (`answers.{key}`). */
            answer_errors: components["schemas"]["FieldError"][];
            /** Format: uuid */
            chain_id: string | null;
            chain_name: string | null;
            /** @description The audience allows the subject. */
            eligible: boolean;
            limit_reached: boolean;
            next_allowed_on: components["schemas"]["CivilDate"] | null;
            /** @description Who would decide each step if every step became active now. */
            steps: components["schemas"]["DryRunStep"][];
        };
        DryRunInput: {
            answers?: Record<string, never> | null;
            /** Format: uuid */
            request_type_id: string;
            /**
             * Format: uuid
             * @description Omit for yourself; anyone else needs `approvals.request.submit_on_behalf` (or `approvals.type.manage`).
             */
            subject_employee_id?: string | null;
            /** @description Test the unpublished draft form (designer test tab; needs `approvals.type.manage`). */
            use_draft?: boolean;
        };
        DryRunStep: {
            actor: components["schemas"]["StepActor"];
            assignee: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            assignee_membership_id: string | null;
            assignee_role_code: string | null;
            /** @description `no_actor` (missing manager, inactive person …), `no_department_head` (nobody heads the unit or a unit above it) or `self_actor`: the step goes to HR admin. `skipped`: the step is passed over. */
            fallback_reason: string | null;
            /** Format: int32 */
            manager_level: number | null;
            role_code: string | null;
        };
        /** @description The outcome of an early settlement. */
        EarlySettlement: {
            /** @description Installments a calculated payroll run already holds: they are deducted by that run. */
            left_in_payroll: components["schemas"]["Money"];
            loan: components["schemas"]["Loan"];
            /**
             * Format: uuid
             * @description The recorded payment (null without a body).
             */
            payment_id: string | null;
            /** @description The amount settled now (to be paid by the employee outside payroll). */
            settled_amount: components["schemas"]["Money"];
        };
        EffectivePermission: {
            code: string;
            scoped: boolean;
            /** @description The union of the non-empty overlaps. */
            scopes: components["schemas"]["EffectiveScope"][];
            via: components["schemas"]["GrantSource"][];
        };
        EffectivePermissionList: {
            /** @description Sorted by code; codes whose every overlap is empty are left out. */
            items: components["schemas"]["EffectivePermission"][];
            /** Format: uuid */
            membership_id: string;
        };
        EffectiveScope: {
            kind: components["schemas"]["EffectiveScopeKind"];
            /** Format: uuid */
            legal_entity_id: string | null;
            /** Format: uuid */
            org_unit_id: string | null;
        };
        /**
         * @description ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF as for assignments; TEAM_IN_* = the holder's reports
         *     who are also in that legal entity / org unit (and its sub-units); SELF_IN_* = the holder himself
         *     while he is in that legal entity / org unit.
         * @enum {string}
         */
        EffectiveScopeKind: "ALL" | "LEGAL_ENTITY" | "ORG_UNIT" | "TEAM" | "SELF" | "TEAM_IN_LEGAL_ENTITY" | "TEAM_IN_ORG_UNIT" | "SELF_IN_LEGAL_ENTITY" | "SELF_IN_ORG_UNIT";
        /** @description One line of the eligibility panel. */
        EligibilityCheck: {
            /**
             * Format: int64
             * @description The value checked (months, halalas, count or basis points; see `code`).
             */
            actual: number | null;
            code: components["schemas"]["EligibilityCode"];
            /**
             * Format: int64
             * @description The policy limit in the same unit.
             */
            limit: number | null;
            outcome: components["schemas"]["CheckOutcome"];
        };
        /**
         * @description SERVICE_MONTHS (months, limit = minimum), ONE_ACTIVE (open loans), MIN_AMOUNT / MAX_AMOUNT / MAX_WAGE_MULTIPLE (halalas), MAX_INSTALLMENTS (count), INSTALLMENT_SHARE (basis points of the monthly wage, warn only — Art. 92 «to confirm»), EXIT_DATE (an end-of-service date is set), PROBATION, ADVANCE_DISABLED, WAGE_UNKNOWN (no contract wage: share and multiple cannot be checked).
         * @enum {string}
         */
        EligibilityCode: "SERVICE_MONTHS" | "ONE_ACTIVE" | "MIN_AMOUNT" | "MAX_AMOUNT" | "MAX_WAGE_MULTIPLE" | "MAX_INSTALLMENTS" | "INSTALLMENT_SHARE" | "EXIT_DATE" | "PROBATION" | "ADVANCE_DISABLED" | "WAGE_UNKNOWN";
        /** @description An emergency contact (decrypted for the reader). */
        EmergencyContact: {
            /** Format: int32 */
            call_order: number;
            /** Format: uuid */
            id: string;
            name: string;
            phone: string;
            relationship: components["schemas"]["EmergencyRelationship"];
            second_phone: string | null;
        };
        /** @description The writable fields of an emergency contact (create and full replace). */
        EmergencyContactInput: {
            /**
             * Format: int32
             * @description 1 = call first, 5 = last.
             */
            call_order: number;
            /** @description 1–200 characters. */
            name: string;
            /** @description 8–15 digits, optionally starting with `+`. */
            phone: string;
            relationship: components["schemas"]["EmergencyRelationship"];
            second_phone?: string | null;
        };
        /** @description An employee's emergency contacts in the order to call them. */
        EmergencyContactList: {
            items: components["schemas"]["EmergencyContact"][];
        };
        /** @enum {string} */
        EmergencyRelationship: "SPOUSE" | "PARENT" | "SIBLING" | "CHILD" | "RELATIVE" | "FRIEND" | "OTHER";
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
        /** @description An employee's days and their totals. */
        EmployeeAttendance: {
            computed_to: components["schemas"]["CivilDate"] | null;
            days: components["schemas"]["AttendanceDay"][];
            /** Format: uuid */
            employee_id: string;
            from: components["schemas"]["CivilDate"];
            totals: components["schemas"]["AttendanceTotals"];
        };
        /** @description Business contact data of an employee; every field may be unknown (null). */
        EmployeeContact: {
            work_email: string | null;
            work_phone: string | null;
            work_phone_extension: string | null;
        };
        /** @description Full replace of the business contact data; a missing field is cleared. */
        EmployeeContactInput: {
            /** @description Stored in lower case. 409 DUPLICATE when another active employee has it. */
            work_email?: string | null;
            /** @description 8–15 digits, optionally starting with `+`. */
            work_phone?: string | null;
            /** @description 1–6 digits; needs a work phone. */
            work_phone_extension?: string | null;
        };
        /** @description A draft with its content. */
        EmployeeDraft: {
            created_at: components["schemas"]["Timestamp"];
            created_by: null | components["schemas"]["EmployeeRef"];
            data: components["schemas"]["EmployeeDraftData"];
            /** @description When it ends unless somebody saves it again (30 days after the last save). */
            expires_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            id: string;
            /** @description When it was last saved. */
            updated_at: components["schemas"]["Timestamp"];
            /** Format: int32 */
            version: number;
        };
        /** @description The first contract of a half-entered person. Nothing is required before the person is finished. */
        EmployeeDraftContract: {
            basic_salary?: null | components["schemas"]["Money"];
            contract_type?: null | components["schemas"]["ContractType"];
            end_date?: null | components["schemas"]["CivilDate"];
            housing_allowance?: null | components["schemas"]["Money"];
            other_allowances?: null | components["schemas"]["Money"];
            probation_end_date?: null | components["schemas"]["CivilDate"];
            start_date?: null | components["schemas"]["CivilDate"];
            /** Format: int32 */
            weekly_hours?: number | null;
        };
        /** @description What is entered so far: the fields of a new employee and his first contract, all optional. They are stored as typed and checked when the person is finished. */
        EmployeeDraftData: {
            birth_date?: null | components["schemas"]["RecordedDate"];
            contract?: null | components["schemas"]["EmployeeDraftContract"];
            employee_code?: string | null;
            family_name_ar?: string | null;
            family_name_en?: string | null;
            first_name_ar?: string | null;
            first_name_en?: string | null;
            gender?: null | components["schemas"]["Gender"];
            hire_date?: null | components["schemas"]["CivilDate"];
            iban?: string | null;
            iqama_number?: string | null;
            /** Format: uuid */
            legal_entity_id?: string | null;
            /** Format: uuid */
            manager_id?: string | null;
            mobile?: string | null;
            national_id?: string | null;
            nationality?: string | null;
            /** Format: uuid */
            org_unit_id?: string | null;
            passport_number?: string | null;
            /** Format: uuid */
            position_id?: string | null;
            second_name_ar?: string | null;
            second_name_en?: string | null;
            /** @description Where the form was left; the server only keeps it. */
            step?: string | null;
            third_name_ar?: string | null;
            third_name_en?: string | null;
        };
        /** @description Makes the employee from the draft. */
        EmployeeDraftFinish: {
            /**
             * Format: int32
             * @description The version that was read; 409 `version` DRAFT_CHANGED when somebody saved meanwhile.
             */
            version: number;
        };
        /** @description A draft in the list: enough to recognise the person, no identity number and no pay. */
        EmployeeDraftItem: {
            created_by: null | components["schemas"]["EmployeeRef"];
            employee_code: string | null;
            expires_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            id: string;
            /** @description First and family name as far as entered. */
            name_ar: string | null;
            name_en: string | null;
            updated_at: components["schemas"]["Timestamp"];
        };
        /** @description The open drafts of the company, last saved first (at most 100). */
        EmployeeDraftList: {
            items: components["schemas"]["EmployeeDraftItem"][];
        };
        /** @description Full replace of a draft's content. */
        EmployeeDraftUpdate: {
            data: components["schemas"]["EmployeeDraftData"];
            /**
             * Format: int32
             * @description The version the change is based on; 409 `version` DRAFT_CHANGED when somebody saved meanwhile.
             */
            version: number;
        };
        /** @description Home data of an employee; every part may be unknown (null). */
        EmployeeHome: {
            home_country_address: null | components["schemas"]["HomeCountryAddress"];
            national_address: null | components["schemas"]["NationalAddress"];
            personal_email: string | null;
        };
        /** @description Full replace of the home data; a missing part is cleared. */
        EmployeeHomeInput: {
            home_country_address?: null | components["schemas"]["HomeCountryAddress"];
            national_address?: null | components["schemas"]["NationalAddress"];
            personal_email?: string | null;
        };
        /**
         * @description The writable fields of an employee (create and full replace). Status changes only through
         *     deactivate. Optional fields may be omitted or null; an empty string is invalid.
         *
         *     Unit, position, manager and work location are set on creation (the work location only
         *     afterwards) and then move with an employment change only. When an employee is replaced, a field
         *     left out or sent with its present value stays; another value, null included, is 409
         *     `USE_EMPLOYMENT_CHANGE` on that field and nothing is saved.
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
            /**
             * Format: uuid
             * @description Not on creation: a value there is 409 `USE_EMPLOYMENT_CHANGE`.
             */
            work_location_id?: string | null;
        };
        /** @description The first page of a person's file. */
        EmployeeOverview: {
            /** @description Today (Asia/Riyadh). */
            as_of: components["schemas"]["CivilDate"];
            employee: components["schemas"]["EmployeeRef"];
            end_date: null | components["schemas"]["CivilDate"];
            ending: components["schemas"]["OverviewEnding"];
            hire_date: components["schemas"]["CivilDate"];
            job: components["schemas"]["OverviewJob"];
            missing: components["schemas"]["OverviewMissing"];
            requests: components["schemas"]["OverviewRequests"];
            status: components["schemas"]["EmployeeStatus"];
            tasks: components["schemas"]["OverviewTasks"];
            today: components["schemas"]["OverviewToday"];
        };
        /** @description A page of employees, by employee code. */
        EmployeePage: {
            items: components["schemas"]["EmployeeSummary"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description The pay of one employee. */
        EmployeePay: {
            /** @description Every recurring component (past, current and future), newest first. */
            components: components["schemas"]["PayComponent"][];
            contract: components["schemas"]["ContractComponents"] | null;
            /** Format: uuid */
            employee_id: string;
            /** @description Contract components + recurring components valid today (halalas). */
            monthly_total: components["schemas"]["Money"];
        };
        /** @description An employee as a board row shows him (no identity numbers). */
        EmployeeRef: {
            employee_code: string;
            full_name_ar: string;
            full_name_en: string;
            /** Format: uuid */
            id: string;
        };
        /** @description A special case of one employee over a date range. */
        EmployeeRule: {
            effective_from: components["schemas"]["CivilDate"];
            effective_to: null | components["schemas"]["CivilDate"];
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            id: string;
            /** @description Days are not judged (no late / absent / overtime). */
            punch_exempt: boolean;
            /** @description The pattern's Ramadan times apply inside the company's Ramadan dates. */
            ramadan_reduced: boolean;
            reason_code: components["schemas"]["EmployeeRuleReason"];
            reason_text: string | null;
        };
        EmployeeRuleDetails: {
            effective_from: components["schemas"]["CivilDate"];
            effective_to?: null | components["schemas"]["CivilDate"];
            punch_exempt: boolean;
            ramadan_reduced: boolean;
            reason_code: components["schemas"]["EmployeeRuleReason"];
            reason_text?: string | null;
        };
        EmployeeRuleInput: {
            effective_from: components["schemas"]["CivilDate"];
            effective_to?: null | components["schemas"]["CivilDate"];
            /** Format: uuid */
            employee_id: string;
            punch_exempt: boolean;
            /** @description At least one of the two is true. */
            ramadan_reduced: boolean;
            reason_code: components["schemas"]["EmployeeRuleReason"];
            /** @description 0–200 characters; no health or religious reasons. */
            reason_text?: string | null;
        };
        EmployeeRuleList: {
            items: components["schemas"]["EmployeeRule"][];
        };
        /** @enum {string} */
        EmployeeRuleReason: "SENIOR" | "FIELD" | "ARRANGEMENT" | "OTHER";
        /**
         * @description Which employees an EMPLOYEE field accepts.
         * @enum {string}
         */
        EmployeeScope: "ANYONE" | "TEAM" | "SAME_UNIT";
        /** @enum {string} */
        EmployeeStatus: "ACTIVE" | "INACTIVE";
        /** @description An employee as listed (no identity numbers, no IBAN), with display names of unit and position. */
        EmployeeSummary: {
            contract_end_date?: null | components["schemas"]["CivilDate"];
            contract_type?: null | components["schemas"]["ContractType"];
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
            /** @description Always sent. */
            manager_name_ar?: string | null;
            manager_name_en?: string | null;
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
            work_email?: string | null;
            /** Format: uuid */
            work_location_id?: string | null;
            work_location_name_ar?: string | null;
            work_location_name_en?: string | null;
        };
        /** @description The employment inside the month and the full wage, as the calculation used them. */
        Employment: {
            /** @description First day of the month inside the employment. */
            first_day: components["schemas"]["CivilDate"];
            /** @description Last day of the month inside the employment. */
            last_day: components["schemas"]["CivilDate"];
            /**
             * Format: int64
             * @description Every fixed component of a full month, in halalas; 0 without a contract.
             */
            monthly_wage: number;
        };
        /** @description A change of an employee's placement with its date, reason and state. */
        EmploymentChange: {
            applied_at: null | components["schemas"]["Timestamp"];
            cancelled_at: null | components["schemas"]["Timestamp"];
            /** @description Empty when nothing was left to change on its date. */
            changes: components["schemas"]["EmploymentFieldChange"][];
            created_at: components["schemas"]["Timestamp"];
            effective_date: components["schemas"]["CivilDate"];
            employee: components["schemas"]["EmployeeRef"];
            failure_code: null | components["schemas"]["EmploymentChangeFailure"];
            /** Format: uuid */
            id: string;
            reason: string;
            /** @description Who entered it; null when that user has no employee record. */
            requested_by: null | components["schemas"]["EmployeeRef"];
            status: components["schemas"]["EmploymentChangeStatus"];
        };
        /**
         * @description Why a waiting change could not be done on its date.
         * @enum {string}
         */
        EmploymentChangeFailure: "EMPLOYEE_INACTIVE" | "BEFORE_HIRE_DATE" | "MANAGER_INACTIVE" | "MANAGER_CYCLE" | "WORK_LOCATION_ARCHIVED" | "LATER_CHANGE";
        /** @description A change of one or more fields from a date, with a reason. */
        EmploymentChangeInput: {
            /** @description 1–4 different fields, each with a value that differs from the present one. */
            changes: components["schemas"]["EmploymentFieldRequest"][];
            /** @description From the hire date to 366 days ahead. Up to today = done at once. */
            effective_date: components["schemas"]["CivilDate"];
            /** @description 3–500 characters; shown in the employee's history. */
            reason: string;
        };
        /** @description An employee's present placement and his changes, latest date first (at most 200). */
        EmploymentChangeList: {
            current: components["schemas"]["EmploymentPlacement"];
            items: components["schemas"]["EmploymentChange"][];
        };
        /** @description A page of the company's changes, earliest date first. */
        EmploymentChangePage: {
            items: components["schemas"]["EmploymentChange"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @enum {string} */
        EmploymentChangeStatus: "SCHEDULED" | "APPLIED" | "CANCELLED" | "FAILED";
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
            /** @description Why, when the line comes from a dated employment change; null otherwise. */
            reason?: string | null;
        };
        /** @description An employee's history, newest first. */
        EmploymentEventList: {
            items: components["schemas"]["EmploymentEvent"][];
        };
        /** @enum {string} */
        EmploymentEventType: "HIRE" | "TRANSFER" | "POSITION_CHANGE" | "MANAGER_CHANGE" | "SALARY_CHANGE" | "CONTRACT_CHANGE" | "TERMINATION";
        /** @enum {string} */
        EmploymentField: "ORG_UNIT" | "POSITION" | "MANAGER" | "WORK_LOCATION";
        /**
         * @description One field of a change. `before` = the value it replaced (APPLIED) or today's value. A name is
         *     null when there is no value, when the record was deleted since, or when the caller may not view
         *     employees (`people.employee.read`).
         */
        EmploymentFieldChange: {
            /** Format: uuid */
            after: string | null;
            after_name: null | components["schemas"]["EmploymentValueName"];
            /** Format: uuid */
            before: string | null;
            before_name: null | components["schemas"]["EmploymentValueName"];
            field: components["schemas"]["EmploymentField"];
        };
        /** @description One field to change and its new value. */
        EmploymentFieldRequest: {
            field: components["schemas"]["EmploymentField"];
            /**
             * Format: uuid
             * @description The id of the unit, position, manager (employee) or work location; null = none.
             */
            value: string | null;
        };
        /** @description Where an employee is placed today. */
        EmploymentPlacement: {
            /** Format: uuid */
            manager_id: string | null;
            /** Format: uuid */
            org_unit_id: string | null;
            /** Format: uuid */
            position_id: string | null;
            /** Format: uuid */
            work_location_id: string | null;
        };
        /** @description The present name of a unit, position, manager or work location. */
        EmploymentValueName: {
            name_ar: string;
            name_en: string;
        };
        /** @description One thing that ends soon or has ended. */
        EndingItem: {
            date: components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description Days from today (Asia/Riyadh); negative = already ended.
             */
            days_left: number;
            document_type: null | components["schemas"]["DocumentType"];
            kind: components["schemas"]["EndingKind"];
            /** @description The subject of a QUALIFICATION, as entered. */
            qualification_subject: string | null;
            /**
             * Format: uuid
             * @description The document, qualification or contract.
             */
            record_id: string;
        };
        /**
         * @description What ends.
         * @enum {string}
         */
        EndingKind: "IDENTITY_DOCUMENT" | "QUALIFICATION" | "CONTRACT_END" | "PROBATION_END";
        /** @description What saving this file would do now. */
        EntryFileCheck: {
            /** Format: int64 */
            already_saved: number;
            /** @description Send it back as `check` to save exactly the READY rows. Null when there is none. */
            check: string | null;
            /** Format: int64 */
            ready: number;
            /** @description Sum of the READY additions. */
            ready_additions: components["schemas"]["Money"];
            /** @description Sum of the READY deductions. */
            ready_deductions: components["schemas"]["Money"];
            /** Format: int64 */
            refused: number;
            /** @description In the order of the file. */
            rows: components["schemas"]["EntryFileRow"][];
        };
        /** @description One filled row of the file. Rows of the template where nothing was typed are left out. */
        EntryFileRow: {
            amount: components["schemas"]["Money"] | null;
            /** @description As typed in the file. */
            employee_code: string;
            /**
             * Format: uuid
             * @description Null: no employee of the run has this number.
             */
            employee_id: string | null;
            employee_name_ar: string | null;
            employee_name_en: string | null;
            kind: components["schemas"]["EntryKind"] | null;
            /** @description The name the entry gets: of a listed type, of a remembered name, or as typed. */
            name_ar: string;
            name_en: string | null;
            /** @description The company does not know this name yet; saving the file remembers it. */
            new_name: boolean;
            note: string | null;
            /** Format: int32 */
            overtime_minutes: number | null;
            /** @description Empty unless REFUSED. `field`: employee_code, kind, name, amount, overtime_minutes, note or row. */
            problems: components["schemas"]["FieldError"][];
            /**
             * Format: int64
             * @description The row number in Excel (the headers are row 1).
             */
            row: number;
            /**
             * @description The run already holds an entry of this employee with this name, with another amount or note: show
             *     it as a warning. The row is saved as one more entry; nothing is replaced.
             */
            same_name_in_run: boolean;
            status: components["schemas"]["EntryRowStatus"];
        };
        /** @description What was saved. */
        EntryFileSaved: {
            /** Format: int64 */
            already_saved: number;
            /** Format: int64 */
            refused: number;
            /**
             * Format: int64
             * @description Entries added now; 0 when the same file had been saved before.
             */
            saved: number;
        };
        /** @enum {string} */
        EntryKind: "ADDITION" | "DEDUCTION" | "OVERTIME";
        /** @description A name an addition or a deduction can be saved with. */
        EntryName: {
            /** @description Send it as `code` of the entry. */
            code: string;
            kind: components["schemas"]["EntryKind"];
            /** @description true: a type every company has; false: a name this company remembers. */
            listed: boolean;
            name_ar: string;
            /** @description Null: no English name, show the Arabic one. */
            name_en: string | null;
        };
        EntryNameList: {
            /**
             * @description Of the asked kind: the listed types, then at most 50 remembered names (the same name first, then
             *     names that start with the letters, then the newest).
             */
            items: components["schemas"]["EntryName"][];
            other_kind: components["schemas"]["EntryName"] | null;
        };
        /**
         * @description What happens to a row of the file. READY: it becomes an entry when the file is saved. REFUSED: it is not
         *     saved, `problems` says why. ALREADY_SAVED: the run already holds this entry, it is not saved again.
         * @enum {string}
         */
        EntryRowStatus: "READY" | "REFUSED" | "ALREADY_SAVED";
        EosLiabilityReport: {
            as_of: components["schemas"]["CivilDate"];
            award_total: components["schemas"]["Money"];
            /** @description By employee code. */
            items: components["schemas"]["EosLiabilityRow"][];
            leave_encashment_total: components["schemas"]["Money"];
            /**
             * Format: int64
             * @description Rows whose wage is missing (NO_CONTRACT); the totals leave them out.
             */
            missing_wage_count: number;
            /** @description The EOS rules version used. */
            rules_effective_from: components["schemas"]["CivilDate"];
            /** @description The rules are seeded values not yet verified against the law. */
            rules_need_verification: boolean;
            total: components["schemas"]["Money"];
        };
        EosLiabilityRow: {
            award: components["schemas"]["Money"] | null;
            employee: components["schemas"]["ReportEmployee"];
            hire_date: components["schemas"]["CivilDate"];
            /**
             * Format: int64
             * @description Unused annual leave, hundredths of a day (the balance's `available`, carry-over cap applied).
             */
            leave_days_x100: number;
            leave_encashment: components["schemas"]["Money"] | null;
            service: components["schemas"]["ServicePeriod"];
            /** Format: int64 */
            service_days: number;
            total: components["schemas"]["Money"] | null;
            wage_base: components["schemas"]["Money"] | null;
            /** @description NO_CONTRACT (wage missing — the amounts are null and left out of the totals), NO_ANNUAL_LEAVE_TYPE. */
            warnings: string[];
        };
        /** @description One self-describing settlement line (ADR-0005). */
        EosLine: {
            /**
             * Format: int64
             * @description Halalas, ≥ 0 (the kind gives the direction).
             */
            amount: number;
            /** @description EOS_FIRST_PERIOD, EOS_LATER_PERIOD, RESIGNATION_REDUCTION, LEAVE_ENCASHMENT, LOAN_OUTSTANDING. */
            code: string;
            kind: components["schemas"]["EosLineKind"];
            /** Format: int64 */
            quantity: number | null;
            /** @description The rate or fraction applied, e.g. "5000bp" or "1/3". */
            rate: string | null;
            unit: components["schemas"]["QuantityUnit"] | null;
        };
        /**
         * @description Earning or deduction.
         * @enum {string}
         */
        EosLineKind: "EARNING" | "DEDUCTION";
        /** @description The rules (one version). */
        EosRules: {
            /**
             * Format: int64
             * @description Share of a month's wage per later year, basis points (Art. 84: 10000 = full month).
             */
            after_rate_bp: number;
            /** @description The award policy of EVERY termination type. */
            awards: {
                [key: string]: components["schemas"]["AwardPolicy"];
            };
            /**
             * Format: int64
             * @description Days of a service year (pro rata of partial years), 360–366.
             */
            days_per_year: number;
            /**
             * Format: int64
             * @description Share of a month's wage per year in the first period, basis points (Art. 84: 5000 = half).
             */
            first_rate_bp: number;
            /**
             * Format: int64
             * @description Years paid at `first_rate_bp` (Art. 84: 5).
             */
            first_years: number;
            /**
             * Format: int64
             * @description The day wage of the leave encashment = monthly wage / this (default 30).
             */
            leave_days_per_month: number;
            /** @description The wage the unused annual leave is paid at (default basic + housing + other). */
            leave_wage_components: components["schemas"]["WageComponent"][];
            /** @description Art. 85, ascending by `min_years`; the first tier must start at 0. */
            resignation_tiers: components["schemas"]["ResignationTier"][];
            /** @description The wage base of the award (default the last actual wage: basic + housing + other). */
            wage_components: components["schemas"]["WageComponent"][];
        };
        /** @description A new rules version. */
        EosRulesInput: {
            effective_from: components["schemas"]["CivilDate"];
            rules: components["schemas"]["EosRules"];
        };
        EosRulesList: {
            /** @description Oldest first. */
            items: components["schemas"]["EosRulesVersion"][];
        };
        /** @description One rules version. */
        EosRulesVersion: {
            created_at: components["schemas"]["Timestamp"];
            effective_from: components["schemas"]["CivilDate"];
            /** Format: uuid */
            id: string;
            /** @description Seeded values: verify with counsel before production use. */
            needs_verification: boolean;
            rules: components["schemas"]["EosRules"];
        };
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
        ExpiringDocumentList: {
            items: components["schemas"]["ExpiringDocument"][];
        };
        /** @description A page of the expiry list, soonest first. */
        ExpiringDocumentPage: {
            items: components["schemas"]["ExpiringDocument"][];
            page: components["schemas"]["PageInfo"];
        };
        ExpiringDocumentsReport: {
            as_of: components["schemas"]["CivilDate"];
            /** @description Soonest first. */
            contracts: components["schemas"]["ContractRow"][];
            /** @description Soonest first. */
            documents: components["schemas"]["DocumentRow"][];
            /** Format: int64 */
            expired_count: number;
            /** Format: int32 */
            within_days: number;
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
        FieldOption: {
            /** @description Stable code (`o1`, `o2` …) generated by the server for a new option; never reused. */
            code?: string | null;
            /** @description 1–100 characters. */
            label_ar: string;
            /** @description 1–100 characters. */
            label_en: string;
        };
        /**
         * @description NUMBER, AMOUNT, DATE (day count from submit), DATE_RANGE (days), SINGLE_CHOICE and YES_NO are usable in chain conditions as `request.{key}`. ATTACHMENT only in a company-defined type (400 `fields[i].field_type` NOT_ALLOWED in a built-in one and in the result of a task).
         * @enum {string}
         */
        FieldType: "SHORT_TEXT" | "LONG_TEXT" | "NUMBER" | "AMOUNT" | "DATE" | "DATE_RANGE" | "SINGLE_CHOICE" | "MULTI_CHOICE" | "YES_NO" | "EMPLOYEE" | "ATTACHMENT";
        /**
         * Format: binary
         * @description The bytes of a file.
         */
        FileContent: string;
        /**
         * @description Something the file should have and does not. `NATIONAL_ID`: The national ID of a Saudi. `IQAMA_NUMBER`: The iqama number of a resident (citizens of the other Gulf states need none). `IDENTITY_DOCUMENT`: The identity card or iqama with its expiry date, so nobody is warned before it ends. `CONTRACT`: No contract that is valid today or starts later (ACTIVE employees only). `MANAGER_INACTIVE`: The manager has left. `WORK_LOCATION`: Only in a company that has work locations. `EMERGENCY_CONTACT`: Only for a reader with `people.personal.read`. `NATIONAL_ADDRESS`: Only for a reader with `people.personal.read`.
         * @enum {string}
         */
        FileGap: "NATIONAL_ID" | "IQAMA_NUMBER" | "IDENTITY_DOCUMENT" | "CONTRACT" | "IBAN" | "MOBILE" | "BIRTH_DATE" | "ORG_UNIT" | "POSITION" | "MANAGER" | "MANAGER_INACTIVE" | "WORK_LOCATION" | "EMERGENCY_CONTACT" | "NATIONAL_ADDRESS";
        FileLink: {
            expires_at: components["schemas"]["Timestamp"];
            /** @description Path on this API, `/v1/files/links/{token}`. Only the signed-in person who asked for it can open it. */
            url: string;
        };
        FileList: {
            items: components["schemas"]["FileRecord"][];
        };
        /** @description One file of a record (never its content). */
        FileRecord: {
            content_type: string;
            created_at: components["schemas"]["Timestamp"];
            file_name: string;
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            owner_id: string;
            owner_type: string;
            /**
             * @description The declared SHA-256 (64 hex characters), only while the bytes have not arrived and only for the
             *     person who registered the file: after a lost answer his screen finds this registration again.
             */
            sha256?: string | null;
            /** Format: int64 */
            size_bytes: number;
            status: components["schemas"]["FileStatus"];
            /** @description When the bytes arrived; null while they have not. */
            uploaded_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            uploaded_by_membership_id: string;
        };
        /**
         * @description AWAITING_UPLOAD: registered, the bytes have not arrived. QUARANTINED: being checked. CLEAN: can be opened. INFECTED: harmful, never opens. SCAN_FAILED: could not be checked, have it checked again or remove it and send another. REMOVED: never returned.
         * @enum {string}
         */
        FileStatus: "AWAITING_UPLOAD" | "QUARANTINED" | "CLEAN" | "INFECTED" | "SCAN_FAILED" | "REMOVED";
        /**
         * @description DEFAULT = no stored value (the default in code) · PLAN = from the subscription plan · TENANT = company override.
         * @enum {string}
         */
        FlagSource: "DEFAULT" | "PLAN" | "TENANT";
        FormChange: {
            field_key: string;
            kind: components["schemas"]["FormChangeKind"];
        };
        /** @enum {string} */
        FormChangeKind: "ADDED" | "CHANGED" | "REMOVED";
        /**
         * @description One form field. Answers: SHORT_TEXT / LONG_TEXT a string; NUMBER an integer in units of 10^-decimals;
         *     AMOUNT an integer in halalas; DATE `YYYY-MM-DD`; DATE_RANGE `{from, to}`; SINGLE_CHOICE an option code;
         *     MULTI_CHOICE a list of option codes; YES_NO a boolean; EMPLOYEE an employee id; ATTACHMENT a list of file ids,
         *     sent before as `unsent` files.
         */
        FormField: {
            /**
             * Format: int32
             * @description NUMBER only, 0–2.
             */
            decimals?: number | null;
            /** @description YES_NO only: the preset value. */
            default_yes?: boolean | null;
            /** @description SINGLE_CHOICE only (default LIST). */
            display?: null | components["schemas"]["ChoiceDisplay"];
            /** @description EMPLOYEE only (default ANYONE). */
            employee_scope?: null | components["schemas"]["EmployeeScope"];
            field_type: components["schemas"]["FieldType"];
            /** @description Up to 200 characters. */
            help_ar?: string | null;
            /** @description Up to 200 characters. */
            help_en?: string | null;
            /** @description `f1`, `f2` … generated by the server for a new field (send null); never reused. */
            key?: string | null;
            /** @description 1–100 characters. */
            label_ar: string;
            /** @description 1–100 characters. */
            label_en: string;
            /**
             * Format: int64
             * @description NUMBER / AMOUNT upper bound.
             */
            max?: number | null;
            /**
             * Format: int32
             * @description DATE_RANGE only: longest period in days (1–366).
             */
            max_days?: number | null;
            /**
             * Format: int32
             * @description DATE only: latest allowed date relative to the submit day.
             */
            max_days_from_today?: number | null;
            /**
             * Format: int32
             * @description ATTACHMENT only: the largest number of files, 1–10 (default 1); all fields of a form together at most 10.
             */
            max_files?: number | null;
            /**
             * Format: int32
             * @description SHORT_TEXT 1–200 (default 100), LONG_TEXT 1–2000 (default 1000).
             */
            max_length?: number | null;
            /**
             * Format: int32
             * @description MULTI_CHOICE only.
             */
            max_picks?: number | null;
            /**
             * Format: int64
             * @description NUMBER / AMOUNT lower bound (same units as the answer).
             */
            min?: number | null;
            /**
             * Format: int32
             * @description DATE only: earliest allowed date relative to the submit day (0 = not before today).
             */
            min_days_from_today?: number | null;
            /**
             * Format: int32
             * @description MULTI_CHOICE only.
             */
            min_picks?: number | null;
            /** @description SINGLE_CHOICE / MULTI_CHOICE: 2–30 options. */
            options?: components["schemas"]["FieldOption"][];
            required?: boolean;
            show_if?: null | components["schemas"]["ShowIf"];
        };
        /** @enum {string} */
        FormStatus: "DRAFT" | "PUBLISHED";
        /** @enum {string} */
        Gender: "MALE" | "FEMALE";
        /** @description One rate version. */
        GosiRate: {
            created_at: components["schemas"]["Timestamp"];
            effective_from: components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description Employee share in basis points (975 = 9.75 %).
             */
            employee_rate_bp: number;
            /** Format: int32 */
            employer_rate_bp: number;
            /** Format: uuid */
            id: string;
            /** @description Highest contribution wage per month (halalas). */
            max_wage: components["schemas"]["Money"];
            /** @description Lowest contribution wage per month (halalas). */
            min_wage: components["schemas"]["Money"];
            /** @description True for the seeded defaults: check them against GOSI before production use. */
            needs_verification: boolean;
            note: string | null;
            regime: components["schemas"]["GosiRegime"];
        };
        /** @description A new rate version. */
        GosiRateInput: {
            effective_from: components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description 0–10000 basis points.
             */
            employee_rate_bp: number;
            /**
             * Format: int32
             * @description 0–10000 basis points.
             */
            employer_rate_bp: number;
            /** @description Halalas, > 0. */
            max_wage: components["schemas"]["Money"];
            /** @description Halalas, ≥ 0 and ≤ `max_wage`. */
            min_wage: components["schemas"]["Money"];
            /** @description Up to 500 characters (the source of the figures). */
            note?: string | null;
            regime: components["schemas"]["GosiRegime"];
        };
        GosiRateList: {
            /** @description By regime, then newest version first. */
            items: components["schemas"]["GosiRate"][];
        };
        /** @enum {string} */
        GosiRegime: "SAUDI_LEGACY" | "SAUDI_NEW" | "NON_SAUDI";
        /**
         * @description Reach of one grant: SELF = only the holder himself · TEAM = the holder's reports (manager chain) ·
         *     ASSIGNED = whatever scope the role was assigned with. The effective reach is the overlap of the
         *     grant reach and the assignment scope.
         * @enum {string}
         */
        GrantReach: "SELF" | "TEAM" | "ASSIGNED";
        /** @description One role that gives the permission ("why?"). */
        GrantSource: {
            assignment_scope: components["schemas"]["ScopeKind"];
            /** @description The overlap; null when it is empty (e.g. TEAM grant on a SELF assignment). */
            effective: null | components["schemas"]["EffectiveScope"];
            grant_reach: components["schemas"]["GrantReach"];
            /** Format: uuid */
            legal_entity_id: string | null;
            /** Format: uuid */
            org_unit_id: string | null;
            role_code: string;
        };
        /**
         * @description A count per group (department, position, gender, …). `key` is the group's id or code; null =
         *     employees without one (e.g. no department).
         */
        GroupCount: {
            /** Format: int64 */
            count: number;
            key: string | null;
            name_ar: string | null;
            name_en: string | null;
        };
        /**
         * @description Who is on the salary handover sheet (card T-0168): everyone in the run, one department with those under
         *     it, or chosen employees. 400 `employee_ids` NOT_WITH_ORG_UNIT (both given), OUT_OF_RANGE (not 1–500),
         *     NOT_IN_RUN (somebody is not in the run or not in your reach); `org_unit_id` / `run_id` NO_EMPLOYEES
         *     (nobody); TOO_MANY_ROWS (more than one file holds); `layout` NOTHING_TO_HAND_OVER (PER_EMPLOYEE and
         *     nobody has an amount).
         */
        HandoverInput: {
            /** @description 1–500 employees of the run; not together with `org_unit_id`. */
            employee_ids?: string[] | null;
            language?: components["schemas"]["PayslipLanguage"] | null;
            layout?: components["schemas"]["HandoverLayout"] | null;
            /**
             * Format: uuid
             * @description A department: the org unit and every unit below it.
             */
            org_unit_id?: string | null;
            /** Format: uuid */
            run_id: string;
        };
        /**
         * @description LIST: one table for everybody. PER_EMPLOYEE: one page for each person with an amount to hand over (the
         *     others are left out), so nobody sees another salary.
         * @enum {string}
         */
        HandoverLayout: "LIST" | "PER_EMPLOYEE";
        /** @description ACTIVE employees in scope, largest groups first. */
        Headcount: {
            by_legal_entity: components["schemas"]["LegalEntityHeadcount"][];
            by_org_unit: components["schemas"]["OrgUnitHeadcount"][];
            /** Format: int64 */
            total: number;
        };
        HeadcountReport: {
            /** @description The counts are of employees employed on this day. */
            as_of: components["schemas"]["CivilDate"];
            /** @description Key = MALE / FEMALE. */
            by_gender: components["schemas"]["GroupCount"][];
            by_legal_entity: components["schemas"]["GroupCount"][];
            /** @description Key = SAUDI / NON_SAUDI. */
            by_nationality_group: components["schemas"]["GroupCount"][];
            /** @description Key = org unit id; null = no department. */
            by_org_unit: components["schemas"]["GroupCount"][];
            /** @description Key = position id; null = no position. */
            by_position: components["schemas"]["GroupCount"][];
            /** @description The movement period. */
            from: components["schemas"]["CivilDate"];
            /** @description One row per month of the period, oldest first. */
            movement: components["schemas"]["MonthMovement"][];
            /** Format: int64 */
            non_saudi_count: number;
            /** Format: int64 */
            saudi_count: number;
            /**
             * Format: int64
             * @description Saudi nationals ÷ total in basis points (10000 = 100 %), rounded; 0 when total is 0. A plain
             *     share of the employees counted here, not an official Saudization (Nitaqat) figure.
             */
            saudi_share_bp: number;
            to: components["schemas"]["CivilDate"];
            /** Format: int64 */
            total: number;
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
        /** @description One history row. */
        HistoryEntry: {
            /** @description The acting person's employee record (T-0140); null for the system or a user without one. */
            actor: null | components["schemas"]["EmployeeRef"];
            /**
             * Format: uuid
             * @description Null = the system (a timeout).
             */
            actor_membership_id: string | null;
            comment: string | null;
            event: components["schemas"]["HistoryEvent"];
            /** Format: uuid */
            id: string;
            occurred_at: components["schemas"]["Timestamp"];
            /** @description Whose delegate acted (T-0140); null when nobody. */
            on_behalf_of: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            on_behalf_of_membership_id: string | null;
            reason: string | null;
            /** Format: uuid */
            request_id: string;
            /** Format: int32 */
            round: number;
            /** Format: int32 */
            step: number | null;
            /** @description The person the step moved to (T-0140); null when none or a role. */
            to: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            to_membership_id: string | null;
            to_role_code: string | null;
        };
        /** @enum {string} */
        HistoryEvent: "SUBMIT" | "RESUBMIT" | "APPROVE" | "REJECT" | "RETURN" | "DELEGATE" | "SKIP" | "ESCALATE" | "CANCEL";
        HistoryPage: {
            items: components["schemas"]["HistoryEntry"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description CSV (header row; columns membership_id, user_id, role_code, grant_reach, assignment_scope, legal_entity_id, org_unit_id, effective_scope). */
        HoldersExport: {
            /** @description The file text (CRLF line ends). */
            content: string;
            /** @description `text/csv`. */
            content_type: string;
            /** @description e.g. `holders_payroll.run.lock.csv`. */
            file_name: string;
        };
        Holiday: {
            /** @description e.g. `EID_AL_FITR`, `NATIONAL_DAY`. */
            code: string;
            holiday_date: components["schemas"]["CivilDate"];
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
        };
        HolidayInput: {
            /** @description `^[A-Z][A-Z0-9_]{0,40}$`. */
            code: string;
            holiday_date: components["schemas"]["CivilDate"];
            name_ar: string;
            name_en: string;
        };
        HolidayList: {
            items: components["schemas"]["Holiday"][];
        };
        /** @description An address outside Saudi Arabia. */
        HomeCountryAddress: {
            /** @description The address as it is written there, 1–500 characters. */
            address: string;
            /** @description 1–100 characters. */
            city?: string | null;
            /** @description ISO 3166-1 alpha-3. */
            country: string;
        };
        /** @description One section card the caller may open. */
        HubSection: {
            /** @description True when the caller holds the section's change permission. */
            can_change: boolean;
            /**
             * Format: int32
             * @description Keys of this section that differ from the default; null for a list section or when the caller may not read its keys.
             */
            changed_count: number | null;
            last_changed_at: null | components["schemas"]["Timestamp"];
            last_changed_by: null | components["schemas"]["SettingChanger"];
            /**
             * Format: int32
             * @description Number of items of a list section (ORG = org units, POSITIONS = positions); null otherwise.
             */
            list_count: number | null;
            section: components["schemas"]["SettingsSection"];
        };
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
        /**
         * @description What happens when a step has no approver (T-0147).
         * @enum {string}
         */
        IfNoActor: "ESCALATE" | "SKIP";
        /**
         * @description What the schedule shows: SCHEDULED, IN_RUN (held by a calculated payroll run), DEDUCTED, CARRIED (its month passed and payroll could not hold it — Art. 93 half-wage cap), POSTPONED (`postponed_from_month` set), SETTLED_EARLY, SETTLED_EOS, CANCELLED (loan rejected / cancelled), RESCHEDULED (replaced by a new schedule version).
         * @enum {string}
         */
        InstallmentState: "SCHEDULED" | "IN_RUN" | "DEDUCTED" | "CARRIED" | "POSTPONED" | "SETTLED_EARLY" | "SETTLED_EOS" | "CANCELLED" | "RESCHEDULED";
        /** @enum {string} */
        InstallmentStatus: "SCHEDULED" | "DEDUCTED" | "SETTLED" | "CANCELLED";
        /**
         * @description The language variant of a letter.
         * @enum {string}
         */
        Language: "AR" | "EN";
        /**
         * @description Beyond the grace, PERIOD_START counts every minute from the period start (the old rule); AFTER_GRACE counts only the minutes beyond the grace.
         * @enum {string}
         */
        LateCountsFrom: "PERIOD_START" | "AFTER_GRACE";
        LeaveBalance: {
            /**
             * Format: int64
             * @description Manual adjustments (opening balance, corrections).
             */
            adjustment_x100: number;
            /**
             * Format: int64
             * @description entitled + adjustment − used − pending − forfeited (may be negative after a correction).
             */
            available_x100: number;
            balance_rule: components["schemas"]["BalanceRule"];
            /**
             * Format: int64
             * @description Hundredths of a day: accrued (ACCRUAL) or the tier total (SICK_TIERS).
             */
            entitled_x100: number;
            /**
             * Format: int64
             * @description Days lost at past service-year ends above the company's carry-over cap (ACCRUAL only).
             */
            forfeited_x100: number;
            leave_type_code: string;
            /**
             * @description Why `available` is lower than entitled + adjustment − used − pending: the days not counted and
             *     the reason (T-0140). Null when every day counts.
             */
            not_counted: null | components["schemas"]["LeaveNotCounted"];
            /**
             * Format: int64
             * @description Days of PENDING requests.
             */
            pending_x100: number;
            /**
             * Format: int64
             * @description APPROVED days.
             */
            used_x100: number;
        };
        /** @description The balance before and after taking the leave back. */
        LeaveBalanceChange: {
            /** @description The day both numbers are counted for. */
            as_of: components["schemas"]["CivilDate"];
            /**
             * Format: int64
             * @description Hundredths of a day. May grow by less than the days of the leave: the carry-over cap also
             *     applies to days that come back to a finished service year.
             */
            available_after_x100: number;
            /**
             * Format: int64
             * @description Hundredths of a day.
             */
            available_before_x100: number;
        };
        /** @description How an approved leave was taken back. */
        LeaveCancellation: {
            cancelled_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            cancelled_by_membership_id: string;
            reason: string;
        };
        /** @description What taking an approved leave back would do. Nothing is changed. */
        LeaveCancellationPreview: {
            /** @description Null for a type without a balance (unpaid, marriage, …). */
            balance: null | components["schemas"]["LeaveBalanceChange"];
            /**
             * Format: int32
             * @description The counted days that come back.
             */
            days: number;
            /** Format: uuid */
            employee_id: string;
            end_date: components["schemas"]["CivilDate"];
            /** Format: uuid */
            leave_request_id: string;
            leave_type_code: string;
            /**
             * @description The pay runs with a day of the leave, oldest first. One that is CALCULATED, REVIEWED or APPROVED
             *     must be calculated again when its pay changes.
             */
            pay_runs: components["schemas"]["LeavePayRun"][];
            /** @description Null = it can be taken back. */
            refusal: null | components["schemas"]["LeaveCancellationRefusal"];
            start_date: components["schemas"]["CivilDate"];
        };
        /**
         * @description Why a leave cannot be taken back here. PAYROLL_LOCKED = a day of it is in a locked pay run:
         *     correct it with an entry in the next run.
         * @enum {string}
         */
        LeaveCancellationRefusal: "PAYROLL_LOCKED";
        /** @description Days of a balance that are not counted, and why. */
        LeaveNotCounted: {
            /**
             * Format: int32
             * @description The company's carry-over cap (setting `leave.annual_carry_over_max_days`): at the end of every
             *     service year whatever is held above it is lost.
             */
            carry_over_max_days: number;
            /**
             * Format: int64
             * @description Hundredths of a day (= `forfeited_x100`), > 0.
             */
            days_x100: number;
            reason: components["schemas"]["LeaveNotCountedReason"];
        };
        /**
         * @description CARRY_OVER_CAP = lost at past service-year ends above the company's carry-over cap.
         * @enum {string}
         */
        LeaveNotCountedReason: "CARRY_OVER_CAP";
        /** @description A pay run with a day of the leave. */
        LeavePayRun: {
            /** Format: uuid */
            legal_entity_id: string;
            period_end: components["schemas"]["CivilDate"];
            period_start: components["schemas"]["CivilDate"];
            /** Format: uuid */
            run_id: string;
            status: components["schemas"]["LeavePayRunStatus"];
        };
        /**
         * @description The state of a pay run, as payroll names it. REVIEWED = sent for approval.
         * @enum {string}
         */
        LeavePayRunStatus: "DRAFT" | "CALCULATED" | "REVIEWED" | "APPROVED" | "LOCKED";
        LeaveReport: {
            /** @description The balances are on this day. */
            as_of: components["schemas"]["CivilDate"];
            by_type: components["schemas"]["LeaveTypeTotal"][];
            /** @description The usage period. */
            from: components["schemas"]["CivilDate"];
            /** @description By employee code, then leave type code. */
            items: components["schemas"]["LeaveRow"][];
            to: components["schemas"]["CivilDate"];
        };
        LeaveRequest: {
            /**
             * Format: uuid
             * @description The approvals request (decide / cancel / history at `/v1/approvals/requests/{id}`).
             */
            approval_request_id: string | null;
            /** @description Only when HR took the leave back after it was approved. Left out otherwise. */
            cancellation?: null | components["schemas"]["LeaveCancellation"];
            created_at: components["schemas"]["Timestamp"];
            /**
             * Format: int32
             * @description Counted days (calendar or working days per the type).
             */
            days: number;
            decided_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            employee_id: string;
            end_date: components["schemas"]["CivilDate"];
            /** Format: uuid */
            id: string;
            leave_type_code: string;
            /**
             * Format: uuid
             * @description The type version the request was counted with.
             */
            leave_type_id: string;
            note: string | null;
            /** @description How the days are paid (sick tiers; one entry for other types). */
            pay_breakdown: components["schemas"]["PayTier"][];
            /** Format: uuid */
            requested_by_membership_id: string | null;
            start_date: components["schemas"]["CivilDate"];
            status: components["schemas"]["LeaveStatus"];
        };
        /** @description A new leave request. */
        LeaveRequestInput: {
            /**
             * Format: uuid
             * @description The employee; omit for yourself (your user must be linked to an employee).
             */
            employee_id?: string | null;
            /** @description Inclusive; start to end spans at most 366 days. */
            end_date: components["schemas"]["CivilDate"];
            leave_type_code: string;
            /** @description Up to 500 characters. */
            note?: string | null;
            start_date: components["schemas"]["CivilDate"];
        };
        LeaveRequestPage: {
            items: components["schemas"]["LeaveRequest"][];
            page: components["schemas"]["PageInfo"];
        };
        LeaveRow: {
            /** Format: int64 */
            adjustment_x100: number;
            /** Format: int64 */
            available_x100: number;
            balance_rule: components["schemas"]["BalanceRule"];
            employee: components["schemas"]["ReportEmployee"];
            /**
             * Format: int64
             * @description Hundredths of a day, as in the balance API.
             */
            entitled_x100: number;
            /** Format: int64 */
            forfeited_x100: number;
            leave_type_code: string;
            leave_type_name_ar: string;
            leave_type_name_en: string;
            /** Format: int64 */
            pending_x100: number;
            /**
             * Format: int64
             * @description Days of APPROVED requests of this type that start in the period.
             */
            taken_in_period_days: number;
            /** Format: int64 */
            used_x100: number;
        };
        /**
         * @description CANCELLED = withdrawn before it was approved, or taken back by HR afterwards (then with `cancellation`).
         * @enum {string}
         */
        LeaveStatus: "PENDING" | "APPROVED" | "REJECTED" | "CANCELLED";
        /**
         * @description A leave type version. The listing shows the version in force today (or, for a type whose
         *     first version starts later, that one).
         */
        LeaveType: {
            /**
             * Format: int32
             * @description ACCRUAL: days per year of service.
             */
            annual_days: number | null;
            /**
             * Format: int32
             * @description ACCRUAL: days per year from `threshold_years` of service on.
             */
            annual_days_after: number | null;
            balance_rule: components["schemas"]["BalanceRule"];
            code: string;
            day_count: components["schemas"]["DayCount"];
            effective_from: components["schemas"]["CivilDate"];
            enabled: boolean;
            /** @description `MALE` / `FEMALE` when only one may take it. */
            gender: string | null;
            /** Format: uuid */
            id: string;
            /** Format: int32 */
            max_days: number | null;
            /** Format: int32 */
            min_days: number | null;
            /** Format: int32 */
            min_service_days: number;
            name_ar: string;
            name_en: string;
            once_per_employment: boolean;
            /**
             * Format: int32
             * @description Pay of the other types in basis points (10000 = full pay, 0 = unpaid).
             */
            pay_bp: number;
            /** @description SICK_TIERS: consecutive pay tiers within a rolling year. */
            pay_tiers: components["schemas"]["PayTier"][] | null;
            /** Format: int32 */
            threshold_years: number | null;
        };
        LeaveTypeList: {
            items: components["schemas"]["LeaveType"][];
        };
        /** @description Per leave type: the sums over the employees. */
        LeaveTypeTotal: {
            /** Format: int64 */
            available_x100: number;
            /** Format: int64 */
            employee_count: number;
            leave_type_code: string;
            name_ar: string;
            name_en: string;
            /** Format: int64 */
            taken_in_period_days: number;
        };
        /** @description A new version of a leave type (a law or policy change from `effective_from` on). */
        LeaveTypeVersionInput: {
            /** Format: int32 */
            annual_days?: number | null;
            /** Format: int32 */
            annual_days_after?: number | null;
            balance_rule: components["schemas"]["BalanceRule"];
            day_count: components["schemas"]["DayCount"];
            effective_from: components["schemas"]["CivilDate"];
            enabled: boolean;
            gender?: string | null;
            /** Format: int32 */
            max_days?: number | null;
            /** Format: int32 */
            min_days?: number | null;
            /** Format: int32 */
            min_service_days: number;
            name_ar: string;
            name_en: string;
            once_per_employment: boolean;
            /** Format: int32 */
            pay_bp: number;
            pay_tiers?: components["schemas"]["PayTier"][] | null;
            /** Format: int32 */
            threshold_years?: number | null;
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
        LegalEntityHeadcount: {
            /** Format: int64 */
            count: number;
            /** Format: uuid */
            legal_entity_id: string;
            name_ar: string;
            name_en: string;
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
        /** @description An HR letter (the PDF itself: `GET /v1/letters/{id}/pdf`). */
        Letter: {
            addressee: string | null;
            /**
             * Format: uuid
             * @description `/v1/approvals/requests/{id}`.
             */
            approval_request_id: string | null;
            created_at: components["schemas"]["Timestamp"];
            decided_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            id: string;
            issued_at: components["schemas"]["Timestamp"] | null;
            issued_on: components["schemas"]["CivilDate"] | null;
            language: components["schemas"]["Language"];
            letter_type: components["schemas"]["LetterType"];
            purpose: string | null;
            /** @description Printed on the letter: `HR-` + 8 hex digits. */
            reference: string;
            revoked_at: components["schemas"]["Timestamp"] | null;
            status: components["schemas"]["LetterStatus"];
        };
        /** @description A new letter request. */
        LetterInput: {
            /** @description To whom (≤ 200 characters): required for EMBASSY (the country) and SALARY_TRANSFER (the bank). */
            addressee?: string | null;
            /**
             * Format: uuid
             * @description The employee; omit for yourself.
             */
            employee_id?: string | null;
            language: components["schemas"]["Language"];
            letter_type: components["schemas"]["LetterType"];
            /** @description Why (≤ 500 characters): required for NOC. */
            purpose?: string | null;
        };
        LetterPage: {
            items: components["schemas"]["Letter"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @enum {string} */
        LetterStatus: "PENDING" | "ISSUED" | "REJECTED" | "CANCELLED" | "REVOKED";
        /** @description A letter template. */
        LetterTemplate: {
            /** @description An inactive template cannot be requested. */
            active: boolean;
            /** @description Paragraphs separated by blank lines, with `{{placeholder}}` tokens. */
            body: string;
            /** Format: uuid */
            id: string;
            language: components["schemas"]["Language"];
            letter_type: components["schemas"]["LetterType"];
            title: string;
            updated_at: components["schemas"]["Timestamp"];
        };
        /** @description A new wording of one template. */
        LetterTemplateInput: {
            active: boolean;
            /** @description 1–8000 characters; only placeholders from the list. */
            body: string;
            /** @description 1–200 characters. */
            title: string;
        };
        /** @description Every template of the company with the placeholder list. */
        LetterTemplateList: {
            items: components["schemas"]["LetterTemplate"][];
            placeholders: components["schemas"]["Placeholder"][];
        };
        /**
         * @description The letter types (wire value = DB value).
         * @enum {string}
         */
        LetterType: "SALARY_CERTIFICATE" | "EXPERIENCE" | "NOC" | "EMBASSY" | "SALARY_TRANSFER";
        /** @description The answer of the public check. */
        LetterVerification: {
            issued_on: components["schemas"]["CivilDate"] | null;
            letter_type: components["schemas"]["LetterType"] | null;
            /** @description True only for an issued letter that was not revoked. */
            valid: boolean;
        };
        /** @description One refused line. */
        LineError: {
            /** @description `MISSING_COLUMNS`, `INVALID_EMPLOYEE_CODE`, `INVALID_TIMESTAMP`, `INVALID_DIRECTION`, `UNREADABLE`, `UNKNOWN_EMPLOYEE`, `FUTURE_TIMESTAMP`, `OUT_OF_SCOPE`. */
            code: string;
            /**
             * Format: int64
             * @description 1-based line number in the file.
             */
            line: number;
        };
        /**
         * @description Kind of a payslip line.
         * @enum {string}
         */
        LineKind: "EARNING" | "DEDUCTION" | "EMPLOYER";
        /**
         * @description The unit of a line's `quantity`.
         * @enum {string}
         */
        LineUnit: "DAYS" | "MINUTES";
        /** @description A loan or salary advance with its schedule and balance. */
        Loan: {
            /**
             * Format: uuid
             * @description `/v1/approvals/requests/{id}`.
             */
            approval_request_id: string | null;
            /** @description Approved but not paid out yet (stage AWAITING_PAYOUT): the amount to pay out, not owed yet. Left out in every other stage. */
            awaiting_payout_amount?: null | components["schemas"]["Money"];
            completed_at: components["schemas"]["Timestamp"] | null;
            completed_via: components["schemas"]["CompletedVia"] | null;
            /** @description When the employee consented to an instalment above the policy share of his wage. */
            consent_at: components["schemas"]["Timestamp"] | null;
            created_at: components["schemas"]["Timestamp"];
            decided_at: components["schemas"]["Timestamp"] | null;
            /** @description The recorded payment; null while not paid out (and for loans from before T-0154). */
            disbursement: components["schemas"]["LoanDisbursement"] | null;
            /** Format: uuid */
            employee_id: string;
            /** @description An open installment falls after the employee's end-of-service month. */
            ends_after_exit: boolean;
            /** @description `YYYY-MM` of the first installment. */
            first_month: string;
            /** Format: uuid */
            id: string;
            /** @description Open installments a calculated payroll run already holds (part of `outstanding`). */
            in_payroll: components["schemas"]["Money"];
            /** Format: int32 */
            installment_count: number;
            installments: components["schemas"]["LoanInstallment"][];
            kind: components["schemas"]["LoanKind"];
            next_installment: components["schemas"]["LoanNextInstallment"] | null;
            note: string | null;
            /** @description Still to be repaid: paid-out ACTIVE loans only, 0 otherwise (T-0193). */
            outstanding: components["schemas"]["Money"];
            principal: components["schemas"]["Money"];
            /** @description Deducted by payroll or settled. */
            repaid: components["schemas"]["Money"];
            /**
             * Format: int32
             * @description Revision of the schedule; sent back by postpone / reschedule / settle (409 STALE when it moved).
             */
            schedule_version: number;
            stage: components["schemas"]["LoanStage"];
            status: components["schemas"]["LoanStatus"];
        };
        /** @description An employee's request to change his repaying loan. POSTPONE: `installment_seqs`; RESCHEDULE: `installment_count` or `monthly_amount` + `from_month`; SETTLE: `amount` (omit = the whole free balance), `effect`, `intended_on`. */
        LoanChangeInput: {
            amount?: components["schemas"]["Money"] | null;
            effect?: components["schemas"]["SettleEffect"] | null;
            /** @description `YYYY-MM`. */
            from_month?: string | null;
            /** Format: int32 */
            installment_count?: number | null;
            installment_seqs?: number[] | null;
            intended_on?: components["schemas"]["CivilDate"] | null;
            kind: components["schemas"]["LoanChangeKind"];
            monthly_amount?: components["schemas"]["Money"] | null;
            /** @description Up to 300 characters. */
            reason?: string | null;
        };
        /** @enum {string} */
        LoanChangeKind: "POSTPONE" | "RESCHEDULE" | "SETTLE";
        /** @description An employee's request to change his loan, with its approval and outcome. */
        LoanChangeRequest: {
            amount: components["schemas"]["Money"] | null;
            /** Format: uuid */
            approval_request_id: string | null;
            /** @description Why it ended without a payment, if a reason was given. Left out otherwise. */
            close_reason?: string | null;
            /** @description When an approved early-payment request ended without a payment (`outcome_code` NOT_PAID or WITHDRAWN). Left out otherwise. */
            closed_at?: null | components["schemas"]["Timestamp"];
            created_at: components["schemas"]["Timestamp"];
            decided_at: components["schemas"]["Timestamp"] | null;
            effect: components["schemas"]["SettleEffect"] | null;
            from_month: string | null;
            /** Format: uuid */
            id: string;
            /** Format: int32 */
            installment_count: number | null;
            installment_seqs: number[];
            intended_on: components["schemas"]["CivilDate"] | null;
            kind: components["schemas"]["LoanChangeKind"];
            /** Format: uuid */
            loan_id: string;
            monthly_amount: components["schemas"]["Money"] | null;
            /** @description NOT_APPLIED: why the approved change could not be applied (IN_PAYROLL, POSTPONE_LIMIT, AFTER_EXIT, NOT_REPAYING, …); PAID_MEANWHILE: an early payment was recorded after this SETTLE request was sent; NOT_PAID / WITHDRAWN: HR closed / the employee withdrew an approved SETTLE request without a payment. */
            outcome_code: string | null;
            reason: string | null;
            status: components["schemas"]["LoanChangeStatus"];
        };
        LoanChangeRequestList: {
            items: components["schemas"]["LoanChangeRequest"][];
        };
        /**
         * @description PENDING approval; APPLIED (postpone / reschedule done); APPROVED (settle: waits for HR to record the payment); NOT_APPLIED (approved but no longer possible, see `outcome_code`); REJECTED; CANCELLED.
         * @enum {string}
         */
        LoanChangeStatus: "PENDING" | "APPROVED" | "APPLIED" | "NOT_APPLIED" | "REJECTED" | "CANCELLED";
        /** @description The recorded payment of the loan to the employee (made outside the system). Date, method and reference are the valid ones: those of the last correction, if there was one. */
        LoanDisbursement: {
            /** @description Every correction, oldest first. Left out when there are none. */
            corrections?: components["schemas"]["LoanPayoutCorrection"][];
            /** @description What was recorded first. Left out when nothing was corrected. */
            first_entry?: null | components["schemas"]["LoanPayoutEntry"];
            method: components["schemas"]["PayoutMethod"];
            note: string | null;
            paid_on: components["schemas"]["CivilDate"];
            /** @description When the payment was first recorded. */
            recorded_at: components["schemas"]["Timestamp"];
            reference: string | null;
        };
        /** @enum {string} */
        LoanEventKind: "REQUESTED" | "APPROVED" | "REJECTED" | "CANCELLED" | "DISBURSED" | "DISBURSEMENT_CORRECTED" | "SHIFTED" | "INSTALLMENT_DEDUCTED" | "POSTPONED" | "RESCHEDULED" | "SETTLED_EARLY" | "SETTLED_EOS" | "COMPLETED" | "CHANGE_REQUESTED" | "CHANGE_DECIDED" | "CHANGE_CLOSED";
        /** @description A new loan or advance request. */
        LoanInput: {
            /** @description The employee agrees to an instalment above the policy share of his wage (stored with the time). */
            consent?: boolean | null;
            /**
             * Format: uuid
             * @description The employee; omit for yourself.
             */
            employee_id?: string | null;
            /** @description `YYYY-MM` of the first installment: this month or later. */
            first_month: string;
            /**
             * Format: int32
             * @description 1–120 monthly installments.
             */
            installment_count: number;
            kind: components["schemas"]["LoanKind"];
            /** @description Up to 500 characters. */
            note?: string | null;
            /** @description Halalas, 100 … 1 000 000 000. */
            principal: components["schemas"]["Money"];
        };
        /** @description One installment of the schedule. */
        LoanInstallment: {
            amount: components["schemas"]["Money"];
            closed_at: components["schemas"]["Timestamp"] | null;
            /** @description `YYYY-MM`: the payroll month it is deducted in. */
            due_month: string;
            /**
             * Format: uuid
             * @description The payroll run that holds (calculated) or deducted it.
             */
            payroll_run_id: string | null;
            /** @description `YYYY-MM` it was due in before it was postponed. */
            postponed_from_month: string | null;
            /**
             * Format: int32
             * @description The schedule version that created it.
             */
            schedule_version: number;
            /** Format: int32 */
            seq: number;
            state: components["schemas"]["InstallmentState"];
            status: components["schemas"]["InstallmentStatus"];
        };
        /** @enum {string} */
        LoanKind: "LOAN" | "ADVANCE";
        LoanKindTotal: {
            /** @description Approved but not paid out yet, not part of `outstanding`. Left out when there is none. */
            awaiting_payout?: null | components["schemas"]["Money"];
            kind: components["schemas"]["LoanKind"];
            /** Format: int64 */
            loan_count: number;
            outstanding: components["schemas"]["Money"];
            principal: components["schemas"]["Money"];
        };
        LoanNextInstallment: {
            amount: components["schemas"]["Money"];
            /** @description `YYYY-MM`. */
            due_month: string;
        };
        LoanPage: {
            items: components["schemas"]["Loan"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description One correction of the payout record: the complete corrected values and why. */
        LoanPayoutCorrection: {
            corrected_at: components["schemas"]["Timestamp"];
            method: components["schemas"]["PayoutMethod"];
            paid_on: components["schemas"]["CivilDate"];
            reason: string;
            reference: string | null;
        };
        /** @description The payout as it was first recorded. */
        LoanPayoutEntry: {
            method: components["schemas"]["PayoutMethod"];
            paid_on: components["schemas"]["CivilDate"];
            reference: string | null;
        };
        /** @description What a loan request would be, without writing anything. */
        LoanPreview: {
            checks: components["schemas"]["EligibilityCheck"][];
            /** @description The instalment is above the policy share of the wage, so the employee's written consent is asked for. */
            consent_required: boolean;
            /** @description No FAIL line. */
            eligible: boolean;
            /**
             * Format: int64
             * @description The largest instalment as basis points of the monthly contract wage; null without a wage.
             */
            installment_share_bp: number | null;
            other_active: components["schemas"]["OtherActiveLoan"][];
            schedule: components["schemas"]["PlannedInstallment"][];
        };
        LoanRow: {
            /** @description Approved but not paid out yet: the amount to pay out. Left out for a paid-out loan. */
            awaiting_payout?: null | components["schemas"]["Money"];
            employee: components["schemas"]["ReportEmployee"];
            /** Format: int32 */
            installment_count: number;
            kind: components["schemas"]["LoanKind"];
            /** Format: uuid */
            loan_id: string;
            /** @description `YYYY-MM` of the next scheduled installment. */
            next_due_month: string | null;
            /** Format: int32 */
            open_installments: number;
            outstanding: components["schemas"]["Money"];
            principal: components["schemas"]["Money"];
            /** @description Deducted by payroll or settled. */
            repaid: components["schemas"]["Money"];
        };
        LoansReport: {
            /** @description The state is the current one (today). */
            as_of: components["schemas"]["CivilDate"];
            /** @description Approved but not paid out yet, not part of `outstanding_total`. Left out when there is none. */
            awaiting_payout_total?: null | components["schemas"]["Money"];
            by_kind: components["schemas"]["LoanKindTotal"][];
            /**
             * Format: int64
             * @description Employees with at least one active loan.
             */
            employee_count: number;
            /** @description By employee code. */
            items: components["schemas"]["LoanRow"][];
            /** Format: int64 */
            loan_count: number;
            outstanding_total: components["schemas"]["Money"];
        };
        /**
         * @description The one vocabulary of a loan's life (spec 13 §1): AWAITING_APPROVAL, AWAITING_PAYOUT (approved, payment not recorded), REPAYING, REPAID, REJECTED, CANCELLED.
         * @enum {string}
         */
        LoanStage: "AWAITING_APPROVAL" | "AWAITING_PAYOUT" | "REPAYING" | "REPAID" | "REJECTED" | "CANCELLED";
        /** @enum {string} */
        LoanStatus: "PENDING" | "ACTIVE" | "COMPLETED" | "REJECTED" | "CANCELLED";
        /** @description Totals over every loan matching the filters. */
        LoanSummary: {
            /**
             * Format: int64
             * @description Approved loans whose payment is not recorded.
             */
            awaiting_payout: number;
            /** @description Their amount; not part of `outstanding_total` or `this_month_total`. Left out when there are none. */
            awaiting_payout_total?: null | components["schemas"]["Money"];
            /**
             * Format: int64
             * @description Repaying loans with an installment whose month passed undeducted.
             */
            carried: number;
            /** Format: int64 */
            count: number;
            /**
             * Format: int64
             * @description Repaying loans with an installment after the employee's end-of-service month.
             */
            ends_after_exit: number;
            outstanding_total: components["schemas"]["Money"];
            principal_total: components["schemas"]["Money"];
            repaid_total: components["schemas"]["Money"];
            /** @description Open installments of paid-out loans due in the current month. */
            this_month_total: components["schemas"]["Money"];
        };
        LoanTimeline: {
            items: components["schemas"]["LoanTimelineEntry"][];
        };
        /** @description One thing that happened to a loan. */
        LoanTimelineEntry: {
            amount: components["schemas"]["Money"] | null;
            at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            change_request_id: string | null;
            /**
             * Format: int32
             * @description SHIFTED: months; POSTPONED: installments; RESCHEDULED: new installment count.
             */
            count: number | null;
            kind: components["schemas"]["LoanEventKind"];
            /** @description `YYYY-MM` the event is about (the installment month, the old first month). */
            month: string | null;
            reason: string | null;
            /** @description `YYYY-MM` it moved to (POSTPONED, SHIFTED, RESCHEDULED). */
            to_month: string | null;
        };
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
            /** @description The employee record linked to this user in the company (T-0140); null when none. */
            employee: null | components["schemas"]["EmployeeRef"];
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
         * @description A day without a check-out is INCOMPLETE (needs a correction, no silent pay) or counted UNTIL_END of the period.
         * @enum {string}
         */
        MissingOutRule: "INCOMPLETE" | "UNTIL_END";
        /**
         * Format: int64
         * @description Amount in halalas (1 SAR = 100 halalas), signed 64-bit integer. Never a decimal.
         * @example 150050
         */
        Money: number;
        /** @description Hires and leavers of one month (inside the period). */
        MonthMovement: {
            /**
             * Format: int64
             * @description Employed on the last day of the month (or the period's last day).
             */
            headcount_end: number;
            /**
             * Format: int64
             * @description Hire date in the month.
             */
            hires: number;
            /**
             * Format: int64
             * @description Last working day (end date) in the month.
             */
            leavers: number;
            /** @description `YYYY-MM`. */
            month: string;
        };
        /** @description A day of this month that changed after the confirmation and was added to a later salary. */
        MyAttendanceDifference: {
            /** @description `YYYY-MM`. */
            added_to_month: string;
            after: components["schemas"]["SheetDayValue"];
            /** @description Null when the day did not enter the confirmed sheet. */
            before: components["schemas"]["SheetDayValue"] | null;
            work_date: components["schemas"]["CivilDate"];
        };
        /** @description The caller's own month. */
        MyAttendanceMonth: {
            /** @description The last judged day; null when no day is over. */
            computed_to: components["schemas"]["CivilDate"] | null;
            confirmed_at: components["schemas"]["Timestamp"] | null;
            /** @description The rows of his days, oldest first. */
            days: components["schemas"]["MyAttendanceMonthItem"][];
            /** @description Differences of this month that were added to a later salary. */
            differences: components["schemas"]["MyAttendanceDifference"][];
            from: components["schemas"]["CivilDate"];
            /** @description He is left out of the sheet; his days do not count yet. */
            left_out: boolean;
            left_out_reason: string | null;
            /** @description `YYYY-MM`. */
            month: string;
            status: components["schemas"]["SheetStatus"];
            to: components["schemas"]["CivilDate"];
            totals: components["schemas"]["SheetTotals"];
            /** @description Confirmed with no effect on pay. */
            without_effect: boolean;
        };
        /** @description One row of one of his days. */
        MyAttendanceMonthItem: {
            /** Format: int64 */
            accepted_minutes: number | null;
            check_in: components["schemas"]["Timestamp"] | null;
            check_out: components["schemas"]["Timestamp"] | null;
            day_status: components["schemas"]["DayStatus"];
            decision: components["schemas"]["SheetDecisionCode"] | null;
            /** Format: int64 */
            early_leave_minutes: number;
            /** Format: int64 */
            late_minutes: number;
            /** Format: int64 */
            overtime_minutes: number;
            reason: string | null;
            /** Format: int64 */
            short_minutes: number;
            state: components["schemas"]["SheetItemState"];
            type: components["schemas"]["SheetItemType"];
            work_date: components["schemas"]["CivilDate"];
        };
        /** @description The caller's own employee record, if his user is linked to one. */
        MyLeave: {
            /** Format: uuid */
            employee_id: string | null;
        };
        /** @description One of the caller's own payslips (a LOCKED run): the list row of the self-service screens. */
        MyPayslipItem: {
            deduction_amount: components["schemas"]["Money"];
            gross_amount: components["schemas"]["Money"];
            locked_at: components["schemas"]["Timestamp"];
            /** @description `YYYY-MM`. */
            month: string;
            net_amount: components["schemas"]["Money"];
            /** Format: uuid */
            payslip_id: string;
            period_end: components["schemas"]["CivilDate"];
            period_start: components["schemas"]["CivilDate"];
            /** Format: uuid */
            run_id: string;
        };
        MyPayslipPage: {
            /** @description Newest month first. */
            items: components["schemas"]["MyPayslipItem"][];
            page: components["schemas"]["PageInfo"];
        };
        MySchedule: {
            days: components["schemas"]["ScheduleDay"][];
            /** Format: uuid */
            employee_id: string;
            from: components["schemas"]["CivilDate"];
            to: components["schemas"]["CivilDate"];
        };
        /**
         * @description The employee home. Every section is `null` when the caller may not read it (or is not linked
         *     to an employee).
         */
        MySummary: {
            /** @description Today (Saudi time). */
            as_of: components["schemas"]["CivilDate"];
            attendance_today: components["schemas"]["AttendanceToday"] | null;
            /**
             * Format: int32
             * @description Custody items with the employee (OPEN).
             */
            custody_open: number | null;
            /**
             * Format: int32
             * @description Of those, items whose receipt is not acknowledged yet.
             */
            custody_unacknowledged: number | null;
            employee_code: string | null;
            /**
             * Format: uuid
             * @description The caller's employee record; null when the membership is not linked to one.
             */
            employee_id: string | null;
            full_name_ar: string | null;
            full_name_en: string | null;
            latest_payslip: components["schemas"]["MyPayslipItem"] | null;
            leave_balances: components["schemas"]["BalanceList"] | null;
            /**
             * Format: int32
             * @description Violations waiting for the approval decision (PENDING_APPROVAL).
             */
            open_violations: number | null;
            /**
             * Format: int32
             * @description The caller's own approval requests still open (IN_APPROVAL or RETURNED to him).
             */
            pending_requests: number | null;
            /** @description The latest letters (at most 5), newest first. */
            recent_letters: components["schemas"]["Letter"][] | null;
        };
        /**
         * @description The employee's own view of a violation (`/v1/me/violations`, T-0131): what was recorded, the
         *     penalty and where it stands, so he can answer it. It leaves out HR's internal fields: the
         *     investigation notes, the warnings, and the approval request and payroll run references. A
         *     separate type on purpose, so a field added to `Violation` never reaches the employee by default.
         */
        MyViolation: {
            /** @description When he confirmed he read the decision (`POST …/acknowledge`). */
            acknowledged_at: components["schemas"]["Timestamp"] | null;
            created_at: components["schemas"]["Timestamp"];
            daily_wage: components["schemas"]["Money"];
            decided_at: components["schemas"]["Timestamp"] | null;
            /** @description `YYYY-MM`: the first payroll month the approved money penalty may be deducted in. */
            deduct_month: string | null;
            deducted_amount: components["schemas"]["Money"];
            deducted_at: components["schemas"]["Timestamp"] | null;
            deduction_amount: components["schemas"]["Money"];
            deduction_status: components["schemas"]["DeductionStatus"];
            discovered_on: components["schemas"]["CivilDate"];
            /** @description The money the penalty takes after his objection was decided (else `deduction_amount`). */
            effective_amount: components["schemas"]["Money"];
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            id: string;
            /** @description When he was notified of the approved penalty. */
            notified_at: components["schemas"]["Timestamp"] | null;
            /**
             * @description APPROVED: the last day he may object (30 days from `notified_at`, official holidays not
             *     counted). `null` otherwise.
             */
            objection_deadline: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            objection_id: string | null;
            objection_status: components["schemas"]["ObjectionStatus"] | null;
            occurred_on: components["schemas"]["CivilDate"];
            /** Format: int32 */
            occurrence: number;
            penalty: components["schemas"]["Penalty"];
            /** Format: int32 */
            prior_count: number;
            /** @description His written statement, `null` until he submits one. */
            statement: string | null;
            /**
             * @description The last day of his statement window; after it the penalty may be decided without his
             *     statement. `null` for violations recorded before T-0142.
             */
            statement_due_on: components["schemas"]["CivilDate"] | null;
            statement_submitted_at: components["schemas"]["Timestamp"] | null;
            status: components["schemas"]["ViolationStatus"];
            violation_code: string;
            violation_name_ar: string | null;
            violation_name_en: string | null;
        };
        MyViolationPage: {
            items: components["schemas"]["MyViolation"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description A Saudi national address. Every field is optional, at least one is needed. */
        NationalAddress: {
            /** @description 4 digits. */
            additional_no?: string | null;
            /** @description 4 digits. */
            building_no?: string | null;
            /** @description 1–100 characters. */
            city?: string | null;
            /** @description 1–100 characters. */
            district?: string | null;
            /** @description 5 digits. */
            postal_code?: string | null;
            /** @description 4 letters and 4 digits. */
            short_address?: string | null;
            /** @description 1–200 characters. */
            street?: string | null;
        };
        NewFileInput: {
            /** @description `application/pdf`, `image/jpeg` or `image/png`. */
            content_type: string;
            /** @description 1–200 characters, with the extension of `content_type`. */
            file_name: string;
            /** Format: uuid */
            owner_id: string;
            /** @description Code of the kind of record the file belongs to; `unsent` while the record does not exist yet. */
            owner_type: string;
            /** @description SHA-256 of the bytes, 64 lower-case hex characters. */
            sha256: string;
            /**
             * Format: int64
             * @description 1 to 10485760 (10 MiB).
             */
            size_bytes: number;
        };
        /** @description Exactly one of `assignee_membership_id` / `pool_role_id`. `close_on_record` (needs `record` of a type with a target state) = RECORD proof; else `checklist_closes` (needs at least one item) = CHECKLIST; else SELF. `repeat` needs `due_on`. */
        NewTaskInput: {
            /** Format: uuid */
            assignee_membership_id?: string | null;
            /** @description 0–50 items, each 1–200 characters. */
            checklist?: string[];
            checklist_closes?: boolean;
            close_on_record?: boolean;
            /** @description Up to 4000 characters. */
            details?: string | null;
            due_at?: components["schemas"]["Timestamp"] | null;
            /** @description Not in the past (company timezone). */
            due_on?: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            pool_role_id?: string | null;
            priority?: components["schemas"]["TaskPriority"] | null;
            record?: components["schemas"]["TaskRecordLink"] | null;
            repeat?: components["schemas"]["TaskRepeatInput"] | null;
            /** Format: uuid */
            subject_employee_id?: string | null;
            /** Format: uuid */
            template_id?: string | null;
            /** @description 3–200 characters. */
            title: string;
        };
        Notification: {
            created_at: components["schemas"]["Timestamp"];
            /** @description The employee it is about; null when there is none (or he no longer exists). */
            employee: null | components["schemas"]["NotificationEmployee"];
            /**
             * Format: uuid
             * @description The record the notification is about (opening it checks your permission again).
             */
            entity_id: string;
            entity_type: components["schemas"]["NotificationEntityType"];
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["NotificationKind"];
            /** @description The legal entity it is about (a payroll run, T-0191); left out when there is none. */
            legal_entity?: null | components["schemas"]["NotificationLegalEntity"];
            params: components["schemas"]["NotificationParams"];
            read: boolean;
        };
        /** @description The employee a notification is about, read live (no identity numbers). */
        NotificationEmployee: {
            employee_code: string;
            full_name_ar: string;
            full_name_en: string;
            /** Format: uuid */
            id: string;
        };
        /**
         * @description The kind of record `entity_id` points to (the screen the UI opens). SCHEDULE = a roster publish batch (T-0144; the employee opens `/me/schedule`). ATTENDANCE_SHEET = his month (`period`).
         * @enum {string}
         */
        NotificationEntityType: "APPROVAL_REQUEST" | "HR_LETTER" | "PAYSLIP" | "CUSTODY_ASSIGNMENT" | "VIOLATION" | "EMPLOYEE" | "IDENTITY_DOCUMENT" | "CONTRACT" | "SCHEDULE" | "TASK" | "LOAN" | "ATTENDANCE_SHEET" | "LEAVE_REQUEST" | "CUSTODY_REQUEST";
        /**
         * @description What happened. Events: APPROVAL_WAITING (a request waits for your decision), REQUEST_APPROVED / REQUEST_REJECTED (your request, or a request about you), LETTER_READY, PAYSLIP_AVAILABLE (the payroll run was locked), CUSTODY_ASSIGNED, VIOLATION_DECIDED, BANK_ACCOUNT_CHANGED (an employee's IBAN changed; the value is never sent). Daily scan: DOCUMENT_EXPIRING, CONTRACT_ENDING, PROBATION_ENDING (at the company's lead days, and 0 = the date has come), CUSTODY_UNACKNOWLEDGED, APPROVAL_PENDING_LONG. Discipline (T-0142): VIOLATION_RECORDED (to the employee: a charge was recorded, `due_date` = last day of his statement window), OBJECTION_SUBMITTED (to the deciders, `due_date` = answer deadline), OBJECTION_DECIDED (to the employee, `decision` = ACCEPTED / AMENDED / REJECTED), OBJECTION_UNANSWERED (daily scan, to the deciders and the employee, `due_date` = the passed answer deadline). Loans (T-0154, to the employee, `period` = YYYY-MM): LOAN_DISBURSED, LOAN_SHIFTED (the schedule moved; `period` = new first month), LOAN_CARRIED (an instalment waits for a later month), LOAN_COMPLETED, LOAN_CHANGE_DECIDED (`decision` = APPLIED / APPROVED / NOT_APPLIED / REJECTED). Attendance sheet (T-0149, to the employee, `period` = the attendance month): ATTENDANCE_OPEN_DAYS (the month ended and days of his still need something; daily scan), ATTENDANCE_CONFIRMED, ATTENDANCE_DIFFERENCE_ADDED (a difference of his was added to a later salary; not sent before payroll reads the sheet). Leave (T-0221, to the employee): LEAVE_CANCELLED (HR took back an approved leave of his, `due_date` = its first day). Approvals (T-0206): APPROVAL_REMINDER (a request still waits for your decision: somebody reminded you, or the time limit is near; `due_date` = the limit or null, `pending_days` = days since it was sent). Custody (T-0154): CUSTODY_DISPUTED (to the custody officers: an employee reported a problem with a hand-over), CUSTODY_REQUEST_WAITING (to the custody officers: a request waits for the hand-over or the collection, `due_date` = the day wanted), CUSTODY_RETURN_DUE (to the employee: an item he holds is expected back on `due_date`), CUSTODY_RETURN_OVERDUE (daily scan, to HR and the direct manager).
         * @enum {string}
         */
        NotificationKind: "APPROVAL_WAITING" | "REQUEST_APPROVED" | "REQUEST_REJECTED" | "LETTER_READY" | "PAYSLIP_AVAILABLE" | "CUSTODY_ASSIGNED" | "VIOLATION_DECIDED" | "BANK_ACCOUNT_CHANGED" | "DOCUMENT_EXPIRING" | "CONTRACT_ENDING" | "PROBATION_ENDING" | "CUSTODY_UNACKNOWLEDGED" | "APPROVAL_PENDING_LONG" | "VIOLATION_RECORDED" | "OBJECTION_SUBMITTED" | "OBJECTION_DECIDED" | "OBJECTION_UNANSWERED" | "SCHEDULE_PUBLISHED" | "TASK_ASSIGNED" | "TASK_DUE_SOON" | "TASK_DUE_TODAY" | "TASK_OVERDUE" | "TASK_ESCALATED" | "TASK_REMINDER" | "TASK_MENTION" | "TASK_DONE" | "TASK_REASSIGNED" | "TASK_CANCELLED" | "LOAN_DISBURSED" | "LOAN_SHIFTED" | "LOAN_CARRIED" | "LOAN_COMPLETED" | "LOAN_CHANGE_DECIDED" | "ATTENDANCE_OPEN_DAYS" | "ATTENDANCE_CONFIRMED" | "ATTENDANCE_DIFFERENCE_ADDED" | "LEAVE_CANCELLED" | "APPROVAL_REMINDER" | "CUSTODY_DISPUTED" | "CUSTODY_REQUEST_WAITING" | "CUSTODY_RETURN_DUE" | "CUSTODY_RETURN_OVERDUE";
        /** @description The legal entity a notification is about, read live (T-0191). */
        NotificationLegalEntity: {
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
        };
        NotificationPage: {
            items: components["schemas"]["Notification"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description The few values the UI needs to write the sentence. Each one is null when it does not apply to the kind. Never a name, an amount, an IBAN or a document number. */
        NotificationParams: {
            /** @description VIOLATION_DECIDED: APPROVED (the penalty stands) or REJECTED. */
            decision: string | null;
            /** @description DOCUMENT_EXPIRING: the document type code (`IQAMA`, `PASSPORT`, …). */
            document_type: string | null;
            /** @description Expiry / contract end / probation end date; CUSTODY_*: the date the asset was handed over, CUSTODY_REQUEST_WAITING: the day wanted, CUSTODY_RETURN_*: the expected return. */
            due_date: null | components["schemas"]["CivilDate"];
            /**
             * Format: uuid
             * @description The approval kinds of a `payroll_run` (T-0191): the legal entity of the run; its name is the
             *     notification's `legal_entity`, read live.
             */
            legal_entity_id?: string | null;
            /** @description LETTER_READY: the letter type code. */
            letter_type: string | null;
            /**
             * Format: int32
             * @description APPROVAL_PENDING_LONG: the days-waiting threshold reached. CUSTODY_UNACKNOWLEDGED: the real days
             *     since the handover when the notification was written (T-0140), 0–36600.
             */
            pending_days: number | null;
            /**
             * @description PAYSLIP_AVAILABLE, and the approval kinds of a `payroll_run`: the payroll month `YYYY-MM`;
             *     ATTENDANCE_*: the attendance month.
             */
            period: string | null;
            /** @description APPROVAL_WAITING / REQUEST_* / APPROVAL_PENDING_LONG: the request type code. */
            request_type_code: string | null;
            /**
             * Format: uuid
             * @description PAYSLIP_AVAILABLE: the payroll run of the payslip.
             */
            run_id: string | null;
            /** @description TASK_*: the task number `TSK-YYYY-NNNNNN` (the title is read live, never stored here). */
            task_number?: string | null;
            /**
             * Format: int32
             * @description Scan alerts: the lead-days threshold reached (0 = the date has come).
             */
            threshold_days: number | null;
        };
        NotificationUnreadCount: {
            /** Format: int64 */
            unread: number;
        };
        /**
         * @description An employee's written objection (grievance) to an approved penalty (Labour Law Art. 72, card
         *     T-0142). One per violation.
         */
        Objection: {
            /** @description AMENDED: the reduced penalty amount (below `penalty_amount`). */
            amended_amount: components["schemas"]["Money"] | null;
            /** @description The company's answer deadline (15 days after submission, Labour Law Art. 72). */
            answer_due_on: components["schemas"]["CivilDate"];
            decided_at: components["schemas"]["Timestamp"] | null;
            /** @description The written answer of the company. */
            decision_reason: string | null;
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            id: string;
            /** @description The deadline the objection was filed against. */
            objection_deadline: components["schemas"]["CivilDate"];
            /** @description Still SUBMITTED after `answer_due_on`. Never decided automatically. */
            overdue: boolean;
            /** @description The money the approved penalty takes (`deduction_amount` of the violation). */
            penalty_amount: components["schemas"]["Money"];
            /**
             * @description Money already deducted above the new amount and not yet refunded: the next payroll run pays
             *     it back (line DISCIPLINARY_REFUND).
             */
            refund_due: components["schemas"]["Money"];
            /** @description Refunded by locked payroll runs. */
            refunded_amount: components["schemas"]["Money"];
            status: components["schemas"]["ObjectionStatus"];
            submitted_at: components["schemas"]["Timestamp"];
            /** @description The employee's objection. */
            text: string;
            /** @description When the daily scan marked it unanswered (deadline passed) and alerted HR. */
            unanswered_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            violation_id: string;
            withdrawn_at: components["schemas"]["Timestamp"] | null;
        };
        /** @description Answer an objection. */
        ObjectionDecisionInput: {
            /**
             * @description AMENDED only (else 422 NOT_ALLOWED): the reduced amount, 1 halala up to below the penalty
             *     amount (never higher, 422 NOT_REDUCED). AMENDED needs a money penalty (422
             *     outcome: AMEND_NEEDS_MONEY_PENALTY).
             */
            amended_amount?: components["schemas"]["Money"] | null;
            outcome: components["schemas"]["ObjectionOutcome"];
            /** @description The written answer, 1–2000 characters. */
            reason: string;
        };
        /** @description File an objection. */
        ObjectionInput: {
            /** @description The written objection, 1–4000 characters. */
            text: string;
        };
        /**
         * @description The company's answer to an objection.
         * @enum {string}
         */
        ObjectionOutcome: "ACCEPTED" | "AMENDED" | "REJECTED";
        ObjectionPage: {
            items: components["schemas"]["Objection"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description SUBMITTED (open), ACCEPTED (penalty voided), AMENDED (penalty reduced), REJECTED (penalty
         *     stands), WITHDRAWN (by the employee while open).
         * @enum {string}
         */
        ObjectionStatus: "SUBMITTED" | "ACCEPTED" | "AMENDED" | "REJECTED" | "WITHDRAWN";
        /**
         * @description What happens when a step stays undecided for `sla_days`.
         * @enum {string}
         */
        OnTimeout: "ESCALATE" | "AUTO_SKIP" | "DELEGATE" | "AUTO_APPROVE";
        /** @enum {string} */
        OpenMode: "DAILY" | "WEEKLY";
        /** @description An org unit. */
        OrgUnit: {
            /**
             * Format: int64
             * @description Employees directly in this unit (ACTIVE only).
             */
            active_employee_count: number;
            code: string | null;
            created_at: components["schemas"]["Timestamp"];
            /** @description The head of the unit (T-0171); null = none. Always sent by the server. */
            head?: null | components["schemas"]["OrgUnitHead"];
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
            /** Format: uuid */
            parent_id: string | null;
            updated_at: components["schemas"]["Timestamp"];
        };
        /** @description The head of an org unit (T-0171). */
        OrgUnitHead: {
            employee: components["schemas"]["EmployeeRef"];
            /** @description Why he cannot approve now; null = he can. */
            issue: null | components["schemas"]["OrgUnitHeadIssue"];
            since: components["schemas"]["CivilDate"];
        };
        OrgUnitHeadcount: {
            /** Format: int64 */
            count: number;
            name_ar: string | null;
            name_en: string | null;
            /**
             * Format: uuid
             * @description Null: employees without an org unit.
             */
            org_unit_id: string | null;
        };
        /** @description Set (or with a null `employee_id`, clear) the head of an org unit. */
        OrgUnitHeadInput: {
            /**
             * Format: uuid
             * @description An ACTIVE employee of this company; null clears the head.
             */
            employee_id: string | null;
            /**
             * @description Head since this day (not in the future, not before his hire date). Omitted = today, or the
             *     recorded day when he is already the head.
             */
            since?: null | components["schemas"]["CivilDate"];
        };
        /**
         * @description Why a unit's own head cannot approve: no head set; he is not an active employee (a recorded leaving
         *     date counts at once, also while it is ahead); he has no active user in this company.
         * @enum {string}
         */
        OrgUnitHeadIssue: "NO_HEAD" | "INACTIVE" | "NO_USER";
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
        /** @description An org unit whose own head cannot approve. */
        OrgUnitWithoutHead: {
            /**
             * Format: int64
             * @description Employees directly in this unit (ACTIVE only).
             */
            active_employee_count: number;
            code: string | null;
            /**
             * Format: uuid
             * @description The nearest unit above whose head can approve: a DEPARTMENT_HEAD step goes to him. Null = nobody up the
             *     tree, the step's "no approver" rule applies.
             */
            covered_by_org_unit_id: string | null;
            issue: components["schemas"]["OrgUnitHeadIssue"];
            name_ar: string;
            name_en: string;
            /** Format: uuid */
            org_unit_id: string;
        };
        OrgUnitWithoutHeadList: {
            items: components["schemas"]["OrgUnitWithoutHead"][];
        };
        OtherActiveLoan: {
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["LoanKind"];
            /** @description The next open installment. */
            monthly_amount: components["schemas"]["Money"];
            outstanding: components["schemas"]["Money"];
            stage: components["schemas"]["LoanStage"];
        };
        /**
         * @description How the amount of an OVERTIME line was calculated (T-0218). All money in halalas:
         *     `hourly_wage = monthly_wage / month_days / day hours`, `hourly_basic` the same from the basic wage,
         *     `hour_amount = hourly_wage + hourly_basic × premium_bp / 10000`, and the line = hours (the line's
         *     minutes / 60) × the hour amount. Every figure here is rounded for reading; the line itself is rounded
         *     once, at the end, so it can differ by a few halalas from the product of the rounded figures.
         */
        OvertimeBasis: {
            /**
             * Format: int64
             * @description Minutes of the day the hour was priced with: 480 for 8 hours, 576 for 9.6.
             */
            day_minutes: number;
            day_rule: components["schemas"]["OvertimeDayRule"];
            /**
             * Format: int64
             * @description What one hour of overtime pays.
             */
            hour_amount: number;
            /**
             * Format: int64
             * @description The hour of the basic wage.
             */
            hourly_basic: number;
            /**
             * Format: int64
             * @description The hour of the full wage.
             */
            hourly_wage: number;
            /**
             * Format: int64
             * @description Days the month was divided by: 30.
             */
            month_days: number;
            /**
             * Format: int64
             * @description The basic wage of a full month.
             */
            monthly_basic: number;
            /**
             * Format: int64
             * @description Every fixed component of a full month.
             */
            monthly_wage: number;
            /**
             * Format: int32
             * @description The part of the hourly basic wage paid on top, in basis points: 5000 = 50 %.
             */
            premium_bp: number;
        };
        /**
         * @description The hours of a day when the overtime hour is priced (setting `payroll.overtime_day_hours`, T-0218).
         *     EIGHT_OR_CONTRACT = 8 hours, or the day of the contract when it is shorter (default); CONTRACT = the
         *     day of the contract. With more than 8 hours a day CONTRACT pays less than the ministry's example.
         *     After a change every CALCULATED run with overtime has `needs_recalculation` true; runs sent
         *     or approved keep their figures until the lock, which refuses those that would pay differently now
         *     (`INPUTS_CHANGED`); locked runs never change.
         * @enum {string}
         */
        OvertimeDayRule: "EIGHT_OR_CONTRACT" | "CONTRACT";
        /** @enum {string} */
        OvertimeMode: "NONE" | "AFTER_END" | "AFTER_TARGET";
        /** @description Today's check-in and check-out (`time.attendance.read`). */
        OverviewAttendance: {
            check_in: null | components["schemas"]["Timestamp"];
            check_out: null | components["schemas"]["Timestamp"];
            shift_end: null | components["schemas"]["Timestamp"];
            shift_start: null | components["schemas"]["Timestamp"];
            state: components["schemas"]["OverviewPartState"];
        };
        /** @description The latest contract, without pay. */
        OverviewContract: {
            contract_type: components["schemas"]["ContractType"];
            end_date: null | components["schemas"]["CivilDate"];
            /** Format: uuid */
            id: string;
            probation_end_date: null | components["schemas"]["CivilDate"];
            start_date: components["schemas"]["CivilDate"];
        };
        /** @description What ends soon or has ended, soonest first. */
        OverviewEnding: {
            items: components["schemas"]["EndingItem"][];
            state: components["schemas"]["OverviewPartState"];
            /**
             * Format: int32
             * @description Days ahead that are looked at.
             */
            within_days: number;
        };
        /** @description The job and who he reports to. */
        OverviewJob: {
            contract: null | components["schemas"]["OverviewContract"];
            legal_entity: components["schemas"]["OverviewName"];
            manager: null | components["schemas"]["EmployeeRef"];
            next_change: null | components["schemas"]["OverviewNextChange"];
            org_unit: null | components["schemas"]["OverviewName"];
            position: null | components["schemas"]["OverviewName"];
            work_location: null | components["schemas"]["OverviewName"];
        };
        /** @description Approved leave (`leave.request.read`). */
        OverviewLeave: {
            current: null | components["schemas"]["OverviewLeaveItem"];
            next: null | components["schemas"]["OverviewLeaveItem"];
            state: components["schemas"]["OverviewPartState"];
        };
        /** @description One approved leave. */
        OverviewLeaveItem: {
            end_date: components["schemas"]["CivilDate"];
            /** Format: uuid */
            leave_request_id: string;
            leave_type_code: string;
            start_date: components["schemas"]["CivilDate"];
        };
        /** @description What the file lacks, most important first. */
        OverviewMissing: {
            items: components["schemas"]["FileGap"][];
            /** @description Whether emergency contact and national address were looked at (`people.personal.read`). */
            personal: components["schemas"]["OverviewPartState"];
            state: components["schemas"]["OverviewPartState"];
        };
        /** @description A unit, position, work location or legal entity with its present name. */
        OverviewName: {
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
        };
        /** @description The next job change that waits for its date. */
        OverviewNextChange: {
            effective_date: components["schemas"]["CivilDate"];
            fields: components["schemas"]["EmploymentField"][];
            /** Format: uuid */
            id: string;
        };
        /**
         * @description Whether a part of the page could be read. `CLOSED`: The reader has no right to it. The part is empty and tells nothing. `FAILED`: It could not be loaded. The part is empty.
         * @enum {string}
         */
        OverviewPartState: "OPEN" | "CLOSED" | "FAILED";
        /** @description A request about the person that waits, without its content. */
        OverviewRequest: {
            /** Format: uuid */
            id: string;
            /** @description The step that waits is past its due time. */
            overdue: boolean;
            request_type_code: string;
            /** @description Sent back: the requester must correct it and send it again. */
            returned: boolean;
            submitted_at: components["schemas"]["Timestamp"];
            type_name_ar: string;
            type_name_en: string;
            waits_for: null | components["schemas"]["EmployeeRef"];
            waits_for_role_code: string | null;
        };
        /** @description Open requests about the person, oldest first (`approvals.request.read`). */
        OverviewRequests: {
            /** @description At most 20. */
            items: components["schemas"]["OverviewRequest"][];
            /** @description There are more than the ones shown. */
            more: boolean;
            state: components["schemas"]["OverviewPartState"];
        };
        /** @description An open task about the person. */
        OverviewTask: {
            assignee: null | components["schemas"]["EmployeeRef"];
            due_on: null | components["schemas"]["CivilDate"];
            /** Format: uuid */
            id: string;
            number: string;
            /** Format: int32 */
            overdue_days: number | null;
            state: components["schemas"]["OverviewTaskState"];
            title: string;
            /** @description The text key of an automatic task, as in the task list. */
            title_key: string | null;
        };
        /** @description Open tasks about the person, newest first (`tasks.task.read`). */
        OverviewTasks: {
            /** @description At most 20. */
            items: components["schemas"]["OverviewTask"][];
            /** @description There are more than the ones shown. */
            more: boolean;
            state: components["schemas"]["OverviewPartState"];
        };
        /**
         * @description OverviewTaskState
         * @enum {string}
         */
        OverviewTaskState: "OPEN" | "IN_PROGRESS" | "WAITING";
        /** @description Where the person is today. */
        OverviewToday: {
            attendance: components["schemas"]["OverviewAttendance"];
            leave: components["schemas"]["OverviewLeave"];
            status: null | components["schemas"]["PresenceStatus"];
        };
        /** @description The `page` object of every list response. */
        PageInfo: {
            /** @description True if another page exists after this one. */
            has_more: boolean;
            /** @description Pass as `cursor` to get the next page. Null exactly when has_more is false. */
            next_cursor: string | null;
        };
        /**
         * @description FIXED = clock-time periods; OPEN = hours only (no lateness, only missing hours).
         * @enum {string}
         */
        PatternKind: "FIXED" | "OPEN";
        /** @description One work period of one weekday (local Saudi time). */
        PatternPeriod: {
            /** @description `HH:MM`; at or before `start_time` = the next day. */
            end_time: string;
            ends_next_day: boolean;
            /**
             * Format: int32
             * @description 1–3, in start order.
             */
            seq: number;
            /** @description `HH:MM`. */
            start_time: string;
            /**
             * Format: int32
             * @description 0–180; not work time (R-WH-06).
             */
            unpaid_break_minutes: number;
            /**
             * Format: int32
             * @description ISO weekday (1 = Monday … 7 = Sunday).
             */
            weekday: number;
        };
        PatternPeriodInput: {
            /** @description `HH:MM`; at or before `start_time` = ends the next day. */
            end_time: string;
            /** @description `HH:MM`, 5-minute steps. */
            start_time: string;
            /**
             * Format: int32
             * @description 0–180, default 0.
             */
            unpaid_break_minutes?: number | null;
            /**
             * Format: int32
             * @description ISO weekday (1 = Monday … 7 = Sunday).
             */
            weekday: number;
        };
        PatternWarning: {
            code: components["schemas"]["PatternWarningCode"];
            /**
             * Format: int32
             * @description ISO weekday the warning is about; null = the whole week.
             */
            weekday: number | null;
        };
        /**
         * @description Saudi labour-law hour limits (knowledge/saudi-labor-rules.md R-WH-01/02/05/07). Warnings only.
         * @enum {string}
         */
        PatternWarningCode: "DAILY_OVER_8" | "WEEKLY_OVER_48" | "NO_BREAK_5H" | "SPAN_OVER_12" | "NO_REST_DAY" | "RAMADAN_OVER_6" | "RAMADAN_WEEKLY_OVER_36";
        /** @description One recurring component. */
        PayComponent: {
            /** @description Monthly amount (halalas). */
            amount: components["schemas"]["Money"];
            code: string;
            created_at: components["schemas"]["Timestamp"];
            effective_from: components["schemas"]["CivilDate"];
            effective_to: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
        };
        /** @description A new recurring component. */
        PayComponentInput: {
            /** @description Monthly amount in halalas, > 0. */
            amount: components["schemas"]["Money"];
            /**
             * @description `^[A-Z][A-Z0-9_]{0,30}$`, not a code that the contract or the calculation
             *     writes itself (BASIC, ABSENCE, LATE, LOAN_INSTALLMENT, …) and not a `NAME_…` code: `code`
             *     RESERVED_CODE.
             */
            code: string;
            effective_from: components["schemas"]["CivilDate"];
            effective_to?: components["schemas"]["CivilDate"] | null;
            /** @description 1–100 characters; not the name of a line that the calculation writes (RESERVED_NAME). */
            name_ar: string;
            /** @description As `name_ar`. */
            name_en: string;
        };
        /** @description The company's name of a pay component code. */
        PayComponentName: {
            code: string;
            name_ar: string;
            name_en: string;
        };
        /** @description The payroll months of one employee in a calendar year (card T-0168). */
        PayHistory: {
            /** Format: uuid */
            employee_id: string;
            /** @description The LOCKED months of `months` only. */
            locked_totals: components["schemas"]["PayHistoryTotals"];
            /** @description Newest first: every month with a payslip or an entry of this employee, in any status. */
            months: components["schemas"]["PayHistoryMonth"][];
            /**
             * Format: int32
             * @description The year answered.
             */
            year: number;
            /** @description The years that hold data of this employee, newest first. */
            years: number[];
        };
        /** @description One payroll month of the employee. Two legal entities in one month are two items. */
        PayHistoryMonth: {
            /** @description This employee's one-off entries of the run, oldest first. */
            entries: components["schemas"]["RunEntry"][];
            /** Format: uuid */
            legal_entity_id: string;
            locked_at: components["schemas"]["Timestamp"] | null;
            /** @description `YYYY-MM`. */
            month: string;
            /** @description As on the run. */
            needs_recalculation: boolean;
            payslip: components["schemas"]["PayHistoryPayslip"] | null;
            period_end: components["schemas"]["CivilDate"];
            period_start: components["schemas"]["CivilDate"];
            /** Format: uuid */
            run_id: string;
            status: components["schemas"]["RunStatus"];
        };
        /** @description The totals of a stored payslip. */
        PayHistoryPayslip: {
            /** @description Every deduction, the GOSI employee share included. */
            deduction_amount: components["schemas"]["Money"];
            gross_amount: components["schemas"]["Money"];
            net_amount: components["schemas"]["Money"];
            /** Format: uuid */
            payslip_id: string;
            /** @description The payslip's warning codes (see Payslip). */
            warnings: string[];
        };
        /** @description The sum of the LOCKED months of the year. */
        PayHistoryTotals: {
            deduction_amount: components["schemas"]["Money"];
            gross_amount: components["schemas"]["Money"];
            /**
             * Format: int64
             * @description Number of LOCKED payslips counted.
             */
            months: number;
            net_amount: components["schemas"]["Money"];
        };
        /** @description One self-describing payslip line (ADR-0005). */
        PayLine: {
            /**
             * Format: int64
             * @description Halalas, ≥ 0 (the kind gives the direction).
             */
            amount: number;
            /**
             * @description Stable English code: BASIC, HOUSING, OTHER, a recurring component code, OVERTIME, ABSENCE,
             *     UNPAID_LEAVE, SICK_LEAVE_REDUCED, LATE, GOSI_EMPLOYEE, GOSI_EMPLOYER, WORK_DAYS_ADDED,
             *     WORK_DAYS_DEDUCTED (days entered by hand, T-0198d), or the code of a one-off
             *     entry. SICK_LEAVE_REDUCED comes once per sick-pay tier of the month (T-0169).
             */
            code: string;
            kind: components["schemas"]["LineKind"];
            /**
             * @description The free name of a one-off entry when the run was calculated (T-0180): it stays when the name
             *     changes later. Not sent for any other line.
             */
            name_ar?: string | null;
            /** @description The English name of `name_ar`. Not sent when there is none. */
            name_en?: string | null;
            overtime?: components["schemas"]["OvertimeBasis"] | null;
            /**
             * Format: int64
             * @description Days or minutes the amount is for, when it is counted.
             */
            quantity: number | null;
            /**
             * Format: int32
             * @description The rate applied, in basis points: the GOSI rate, or for SICK_LEAVE_REDUCED the share of the
             *     daily wage deducted (2500 = the day is paid at 75 %).
             */
            rate_bp: number | null;
            unit: components["schemas"]["LineUnit"] | null;
        };
        /**
         * @description How a person can be paid, as far as the system knows it (T-0198).
         * @enum {string}
         */
        PaymentMethod: "BANK_TRANSFER" | "NO_BANK_ACCOUNT";
        /** @enum {string} */
        PayoutMethod: "BANK_TRANSFER" | "CASH" | "CHEQUE";
        PayrollAmounts: {
            deductions: components["schemas"]["Money"];
            /** Format: int64 */
            employee_count: number;
            /** @description GOSI employee share (part of the deductions). */
            gosi_employee: components["schemas"]["Money"];
            /** @description GOSI employer share (paid on top, not part of gross or net). */
            gosi_employer: components["schemas"]["Money"];
            gross: components["schemas"]["Money"];
            net: components["schemas"]["Money"];
        };
        /**
         * @description STOPS = he is not paid, or the bank file leaves him out. CHANGES = he is paid, but the amount may be wrong or still change.
         * @enum {string}
         */
        PayrollCheckEffect: "STOPS" | "CHANGES";
        /** @description One person with everything found about him. */
        PayrollCheckPerson: {
            employee: components["schemas"]["EmployeeRef"];
            /** @description What stops the salary first. Never empty. */
            reasons: components["schemas"]["PayrollCheckReason"][];
        };
        /**
         * @description Where a reason is repaired: the contracts, the bank account or the identity number of the employee; the leave request, the attendance correction or the loan in `record_id`; his attendance of the month; the payroll run (entries and payslip).
         * @enum {string}
         */
        PayrollCheckPlace: "CONTRACT" | "BANK_ACCOUNT" | "IDENTITY" | "LEAVE_REQUEST" | "ATTENDANCE_CORRECTION" | "LOAN" | "ATTENDANCE" | "RUN";
        /** @description One thing that stops or spoils a salary. */
        PayrollCheckReason: {
            /**
             * Format: uuid
             * @description The approval request that waits; null when nothing is waiting in approvals.
             */
            approval_request_id: string | null;
            /** @description NO_CONTRACT (none covers the month), CONTRACT_ENDED (the last one ended before it, on `until`), NO_IBAN, NO_ID_NUMBER, NET_NEGATIVE, NET_ZERO (nothing to pay), CONTRACT_ENDS_IN_MONTH (on `until`, he stays employed, and the calculation still pays the days after it), LEAVE_WAITING, CORRECTION_WAITING, LOAN_NOT_PAID_OUT (an installment is due, but the payment of the loan is not recorded, so nothing is deducted), LOAN_CHANGE_WAITING; and every other code of `Payslip.warnings` that is about one person. */
            code: string;
            effect: components["schemas"]["PayrollCheckEffect"];
            /** @description First day of a waiting leave; the day of a waiting correction. */
            from: components["schemas"]["CivilDate"] | null;
            place: components["schemas"]["PayrollCheckPlace"];
            /**
             * Format: uuid
             * @description The record to open; null when `place` is about the employee or the run.
             */
            record_id: string | null;
            /** @description Last day of a waiting leave; the day of a waiting correction; the last day of a contract. */
            until: components["schemas"]["CivilDate"] | null;
        };
        PayrollDepartmentTotal: {
            amounts: components["schemas"]["PayrollAmounts"];
            name_ar: string | null;
            name_en: string | null;
            /**
             * Format: uuid
             * @description Null: employees without a department.
             */
            org_unit_id: string | null;
        };
        /** @description What stops or spoils a salary of one legal entity and month, as of now. */
        PayrollMonthCheck: {
            /**
             * Format: int64
             * @description Everyone the run covers.
             */
            employee_count: number;
            /** @description By employee code; empty = nothing found, the month can start. */
            items: components["schemas"]["PayrollCheckPerson"][];
            /** Format: uuid */
            legal_entity_id: string;
            /** @description `YYYY-MM`. */
            month: string;
            /** @description About the whole month, not a person: ATTENDANCE_PARTIAL (days of the month are not over), NO_ATTENDANCE_RECORDED (nobody has a punch, so attendance changes no pay). */
            month_notes: string[];
            /**
             * Format: uuid
             * @description The run of the month; null when nobody created it yet.
             */
            run_id: string | null;
            /** @description From REVIEWED on, the calculation's warnings are those of the stored payslips. */
            run_status: components["schemas"]["RunStatus"] | null;
            /**
             * Format: int64
             * @description People with at least one reason that STOPS the salary.
             */
            stopped_count: number;
        };
        /** @description Where the payroll month of one legal entity stands. */
        PayrollMonthState: {
            /** Format: uuid */
            legal_entity_id: string;
            /** @description `YYYY-MM`. */
            month: string;
            /** @description The last day of the month is over. */
            month_over: boolean;
            /** @description The step with state NOW; null when the run is locked. */
            next_step: components["schemas"]["PayrollMonthStepCode"] | null;
            /** @description Null when nobody created it yet. */
            run: components["schemas"]["PayrollRun"] | null;
            /** @description All six, in order. */
            steps: components["schemas"]["PayrollMonthStep"][];
        };
        /** @description One step of a payroll month. */
        PayrollMonthStep: {
            /** @description Null when it is not done, and always for REQUESTS. */
            done_at: components["schemas"]["Timestamp"] | null;
            /** @description False: the server lets the run go on without this step. */
            required: boolean;
            state: components["schemas"]["PayrollMonthStepState"];
            step: components["schemas"]["PayrollMonthStepCode"];
            /**
             * Format: int64
             * @description REQUESTS: how many wait. 0 for the other steps.
             */
            waiting_count: number;
            /** @description Who can do it: the approvers of what waits, else those who hold the right. By employee code, at most 10. Empty when it is done or passed, when the approver is not known before the run is sent, and for users without an employee record. */
            waits_for: components["schemas"]["EmployeeRef"][];
            /**
             * Format: int64
             * @description All of them, also those not named in `waits_for`.
             */
            waits_for_count: number;
            /** @description The caller is one of them. */
            waits_for_you: boolean;
        };
        /**
         * @description In this order. ATTENDANCE = the sheet of the month is confirmed. REQUESTS = no leave, attendance correction or loan change that touches the month waits. CALCULATE = calculated, and nothing asks for a new calculation. SEND = sent for approval.
         * @enum {string}
         */
        PayrollMonthStepCode: "ATTENDANCE" | "REQUESTS" | "CALCULATE" | "SEND" | "APPROVE" | "LOCK";
        /**
         * @description NOW = the one thing to do now. LATER = its turn comes later. PASSED = the run was sent without it.
         * @enum {string}
         */
        PayrollMonthStepState: "DONE" | "NOW" | "LATER" | "PASSED";
        PayrollReport: {
            /** @description Largest amount first. */
            by_component: components["schemas"]["ComponentTotal"][];
            by_org_unit: components["schemas"]["PayrollDepartmentTotal"][];
            /** @description By employee code. */
            items: components["schemas"]["PayrollRow"][];
            /** Format: uuid */
            legal_entity_id: string;
            legal_entity_name_ar: string;
            legal_entity_name_en: string;
            /** @description `YYYY-MM`. */
            month: string;
            /** Format: uuid */
            run_id: string;
            status: components["schemas"]["RunStatus"];
            /** @description The payslips counted (in scope and in the department filter). */
            totals: components["schemas"]["PayrollAmounts"];
        };
        PayrollRow: {
            deductions: components["schemas"]["Money"];
            employee: components["schemas"]["ReportEmployee"];
            gosi_employee: components["schemas"]["Money"];
            gosi_employer: components["schemas"]["Money"];
            gross: components["schemas"]["Money"];
            net: components["schemas"]["Money"];
        };
        /** @description A payroll run with its totals. */
        PayrollRun: {
            /**
             * Format: uuid
             * @description The approvals request of the latest review (`/v1/approvals/requests/{id}`).
             */
            approval_request_id: string | null;
            approved_at: components["schemas"]["Timestamp"] | null;
            calculated_at: components["schemas"]["Timestamp"] | null;
            created_at: components["schemas"]["Timestamp"];
            deduction_total: components["schemas"]["Money"];
            /** Format: int32 */
            employee_count: number;
            /** @description GOSI employer share (paid by the company on top of gross). */
            employer_contribution_total: components["schemas"]["Money"];
            gross_total: components["schemas"]["Money"];
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            legal_entity_id: string;
            locked_at: components["schemas"]["Timestamp"] | null;
            /** @description `YYYY-MM`. */
            month: string;
            /**
             * @description An entry changed after the calculation, or sending or locking the run was refused because the pay
             *     changed: the totals are out of date and the run cannot be sent for approval until it is
             *     calculated again. False is no promise: the inputs are checked when the run is sent and locked (T-0217).
             */
            needs_recalculation: boolean;
            net_total: components["schemas"]["Money"];
            period_end: components["schemas"]["CivilDate"];
            period_start: components["schemas"]["CivilDate"];
            reviewed_at: components["schemas"]["Timestamp"] | null;
            status: components["schemas"]["RunStatus"];
            /**
             * Format: int32
             * @description Payslips with at least one warning.
             */
            warning_count: number;
        };
        /** @description A new run. */
        PayrollRunInput: {
            /** Format: uuid */
            legal_entity_id: string;
            /** @description `YYYY-MM`. */
            month: string;
        };
        PayrollRunPage: {
            items: components["schemas"]["PayrollRun"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description One employee's payslip in a run. */
        Payslip: {
            /**
             * @description The company's names of the line codes that are this employee's own pay components or free names
             *     (the names the PDF prints). Filled when ONE payslip is read; always empty in the list of a run.
             */
            component_names: components["schemas"]["PayComponentName"][];
            /** Format: int32 */
            days_in_period: number;
            deduction_amount: components["schemas"]["Money"];
            /**
             * Format: int32
             * @description Days of the month inside the employment.
             */
            employed_days: number;
            /** @description The employee code when the run was calculated. */
            employee_code: string;
            /** Format: uuid */
            employee_id: string;
            /** @description GOSI employer share (not paid to the employee). */
            employer_contribution: components["schemas"]["Money"];
            facts: components["schemas"]["PayslipFacts"];
            gosi_regime: components["schemas"]["GosiRegime"] | null;
            gross_amount: components["schemas"]["Money"];
            /** Format: uuid */
            id: string;
            lines: components["schemas"]["PayLine"][];
            /** @description gross − deductions (may be negative: warning NET_NEGATIVE). */
            net_amount: components["schemas"]["Money"];
            /** Format: uuid */
            run_id: string;
            /**
             * @description NO_CONTRACT, NET_NEGATIVE, ATTENDANCE_PARTIAL, PENALTIES_OVER_MONTHLY_CAP (Art. 70),
             *     DEDUCTIONS_OVER_HALF_WAGE (Art. 93: loans / penalties carried forward),
             *     MANUAL_DEDUCTIONS_OVER_HALF_WAGE (the run's own deduction entries alone exceed what half the
             *     wage leaves after the GOSI employee share; not cut — HR entered them),
             *     ATTENDANCE_NOT_PRICED (early leave, short hours or missing punches were counted but nothing is
             *     deducted for them; the counts are in `facts`, T-0169),
             *     NO_ATTENDANCE_RECORDED (nobody in the run has a punch in the month, so attendance changed no
             *     pay, T-0182),
             *     DEDUCTED_DAYS_MAY_REPEAT (days taken off by hand have no date, and the month also has absence, unpaid
             *     leave or unpaid sick days: the same day may be deducted twice; the counts are in `work_days`, T-0216),
             *     UNPAID_DAYS_OVER_EMPLOYMENT (those days together are more than `employed_days`, T-0216).
             */
            warnings: string[];
            /**
             * @description Days paid and not paid, why, and the amount each reason moved (T-0198d). Read from `lines` and
             *     `facts`: also for payslips calculated before.
             */
            work_days: components["schemas"]["WorkDays"];
        };
        /**
         * @description A person of the payroll table as recorded today, not when the run was calculated. Match it to a payslip
         *     by `employee_id`.
         */
        PayslipEmployee: {
            /** @description The employee number today. */
            employee_code: string;
            /** Format: uuid */
            employee_id: string;
            /** @description The job title; null when none is set. */
            job_title_ar: string | null;
            job_title_en: string | null;
            /** @description ISO 3166-1 alpha-3 (card T-0201). */
            nationality: string;
            /** @description The department (org unit); null when none is set. */
            org_unit_name_ar: string | null;
            org_unit_name_en: string | null;
            /** @description Never with a bank number. */
            payment_method: components["schemas"]["PaymentMethod"];
        };
        /** @description What a payslip was calculated from. */
        PayslipFacts: {
            /**
             * Format: int64
             * @description Absent work days of the month (attendance).
             */
            absent_days: number;
            attendance_computed_to: components["schemas"]["CivilDate"] | null;
            /**
             * @description Loan installments and disciplinary penalties due this month but NOT deducted because of the
             *     legal caps (T-0125): they carry to the next run. Empty for payslips calculated before.
             */
            carried_forward?: components["schemas"]["CarriedLine"][];
            /**
             * Format: int64
             * @description Early-leave minutes of the month (attendance). Counted, NOT deducted (T-0169); 0 for payslips
             *     calculated before.
             */
            early_leave_minutes?: number;
            employment?: components["schemas"]["Employment"] | null;
            /**
             * Format: int64
             * @description Late minutes of the month (attendance).
             */
            late_minutes: number;
            /**
             * Format: int64
             * @description Days with only one of check-in / check-out (attendance). Counted, NOT deducted (T-0169); 0 for
             *     payslips calculated before.
             */
            missing_punch_days?: number;
            /**
             * Format: int64
             * @description Overtime minutes entered on the run.
             */
            overtime_minutes: number;
            /**
             * Format: int64
             * @description Scheduled minutes not worked: missing hours of an open day, a missed period (attendance).
             *     Counted, NOT deducted (T-0169); 0 for payslips calculated before.
             */
            short_minutes?: number;
            /**
             * Format: int64
             * @description Approved unpaid leave days in the month (leave).
             */
            unpaid_leave_days: number;
        };
        /**
         * @description The language of a payslip PDF (same codes as the letters).
         * @enum {string}
         */
        PayslipLanguage: "AR" | "EN";
        PayslipPage: {
            /** @description The people of `items`, by employee code: what the payroll table shows next to the amounts. */
            employees?: components["schemas"]["PayslipEmployee"][];
            /** @description By employee code. */
            items: components["schemas"]["Payslip"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description Whose payslips go into one PDF (card T-0198). One file holds at most 200 people: 400 `employee_ids`
         *     TOO_MANY above it (also when the whole run is asked for and has more): ask again in parts. 400
         *     `employee_ids` REQUIRED (an empty list); `employee_ids[n]` NOT_IN_RUN for every chosen person without a
         *     payslip in this run. Nothing is printed then.
         */
        PayslipsPdfInput: {
            /** @description 1–200 employees of the run; omit for everyone. */
            employee_ids?: string[] | null;
            language?: components["schemas"]["PayslipLanguage"] | null;
        };
        /** @description `days` paid at `pay_bp` (10000 = full pay). */
        PayTier: {
            /** Format: int32 */
            days: number;
            /** Format: int32 */
            pay_bp: number;
        };
        /**
         * Format: binary
         * @description A PDF document.
         */
        PdfDocument: string;
        /** @description The penalty of one occurrence. */
        Penalty: {
            /**
             * Format: int32
             * @description DEDUCTION only: share of the daily wage in basis points, 1–50000 (10000 = one day).
             */
            deduction_bp: number | null;
            kind: components["schemas"]["PenaltyKind"];
            /**
             * Format: int32
             * @description SUSPENSION only: days without pay, 1–5.
             */
            suspension_days: number | null;
        };
        /** @enum {string} */
        PenaltyKind: "WRITTEN_WARNING" | "DEDUCTION" | "SUSPENSION" | "DISMISSAL_WITH_AWARD" | "DISMISSAL_WITHOUT_AWARD" | "WITHHOLD_RAISE" | "DEFER_PROMOTION";
        /** @description Which penalty would apply (nothing is written). */
        PenaltyPreviewInput: {
            /** Format: uuid */
            employee_id: string;
            occurred_on: components["schemas"]["CivilDate"];
            violation_code: string;
        };
        /** @description The penalty the table proposes for a violation. */
        PenaltyProposal: {
            /** @description Basic salary / 30 on `occurred_on` (0 without a contract). */
            daily_wage: components["schemas"]["Money"];
            /** @description The money the penalty takes (DEDUCTION / SUSPENSION), else 0. */
            deduction_amount: components["schemas"]["Money"];
            /** Format: uuid */
            employee_id: string;
            occurred_on: components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description 1–4 (the 4th step applies to every later occurrence).
             */
            occurrence: number;
            penalty: components["schemas"]["Penalty"];
            /**
             * Format: int32
             * @description Earlier APPROVED penalties of the same type whose notification date (else decision date)
             *     lies in the 180 days up to `occurred_on` (Labour Law Art. 68).
             */
            prior_count: number;
            violation_code: string;
            /**
             * @description NO_CONTRACT, DISMISSAL_NEEDS_EOS, TABLE_NEEDS_VERIFICATION. (DISCOVERED_OVER_30_DAYS_AGO is
             *     a 422 since T-0128; violations recorded before may still carry it.)
             */
            warnings: string[];
        };
        PeopleEvents: {
            /** @description Birthdays this week; empty when not enabled. */
            birthdays: components["schemas"]["PersonDate"][];
            /** @description Whether the company shows birthdays (setting `today.show_birthdays`). */
            birthdays_enabled: boolean;
            new_hires: components["schemas"]["PersonDate"][];
            week_end: components["schemas"]["CivilDate"];
            week_start: components["schemas"]["CivilDate"];
        };
        PermissionHolder: {
            /** @description The holder's employee record in the company (T-0140); null when none. */
            employee: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            membership_id: string;
            scopes: components["schemas"]["EffectiveScope"][];
            /** Format: uuid */
            user_id: string;
            via: components["schemas"]["GrantSource"][];
        };
        PermissionHolderList: {
            code: string;
            items: components["schemas"]["PermissionHolder"][];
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
            /**
             * @description Tree group of the roles screen (spec 06 §8.3): the module, except `alerts.*` which joins
             *     `today`.
             */
            group: string;
            module: string;
            /** @description Codes this permission needs to be useful (shown in the info panel; not enforced on save). */
            requires: string[];
            /**
             * @description The permission is about people, so a grant takes a reach (SELF / TEAM / ASSIGNED). false =
             *     company-wide or about the holder himself: only ASSIGNED is accepted.
             */
            scoped: boolean;
            /** @description Reaches pay data or changes settings that affect everyone (marked in the UI; adding it raises a security alert). */
            sensitive: boolean;
        };
        /** @description An employee with a date (hire date, this year's birthday). */
        PersonDate: {
            date: components["schemas"]["CivilDate"];
            employee: components["schemas"]["EmployeeRef"];
        };
        /** @description What to print. */
        PersonSummaryInput: {
            language?: null | components["schemas"]["PayslipLanguage"];
            /** @description At least one, each once, in the order of the paper. 400 `parts` REQUIRED or DUPLICATE. */
            parts: components["schemas"]["SummaryPart"][];
        };
        /** @description One placeholder a template may use. */
        Placeholder: {
            description: string;
            /** @description Written as `{{key}}` in a template. */
            key: string;
        };
        PlannedInstallment: {
            amount: components["schemas"]["Money"];
            balance_after: components["schemas"]["Money"];
            /** @description `YYYY-MM`. */
            due_month: string;
            /** Format: int32 */
            seq: number;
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
        PostponeInput: {
            /** @description 1–12 free SCHEDULED installments. */
            installment_seqs: number[];
            /** @description 10–300 characters; stays under RLS, never logged. */
            reason: string;
            /**
             * Format: int32
             * @description The loan's `schedule_version` the caller saw (409 STALE otherwise; makes a retry safe).
             */
            schedule_version: number;
        };
        /**
         * @description Where an employee is today. `AT_WORK`: Checked in and not out again, also on a day off. `CHECKED_OUT`: Was at work today and checked out. `NOT_CHECKED_IN`: A work day without a check-in, and the working hours are not over. `ABSENT`: The working hours are over without a check-in. `ON_LEAVE`: Approved leave. `HOLIDAY`: A public holiday. `DAY_OFF`: Not a work day of his pattern. `NOT_SCHEDULED`: No work pattern applies, or it names no days. `EXEMPT`: Does not have to check in. `NOT_EMPLOYED`: Before the first or after the last day of employment.
         * @enum {string}
         */
        PresenceStatus: "AT_WORK" | "CHECKED_OUT" | "NOT_CHECKED_IN" | "ABSENT" | "ON_LEAVE" | "HOLIDAY" | "DAY_OFF" | "NOT_SCHEDULED" | "EXEMPT" | "NOT_EMPLOYED";
        PreviewCount: {
            code: string;
            /**
             * Format: int64
             * @description Employees the permission would reach; null for a permission not about people.
             */
            people: number | null;
        };
        PublishCheck: {
            changes: components["schemas"]["FormChange"][];
            /** @description Blocking: NO_FIELDS, NO_FALLBACK, CONDITION_FIELD_MISSING, AUDIENCE_EMPTY, NOTHING_TO_PUBLISH. */
            errors: components["schemas"]["PublishIssue"][];
            /**
             * Format: int32
             * @description The version a publish would create; send it as `expected_draft_version`.
             */
            next_version: number;
            /** @description FALLBACK_ONLY, INACTIVE_PERSON, FIELD_REMOVED. */
            warnings: components["schemas"]["PublishIssue"][];
        };
        PublishInput: {
            /**
             * Format: int32
             * @description `next_version` of the check the admin reviewed; another value → 409.
             */
            expected_draft_version: number;
        };
        PublishIssue: {
            code: string;
            /** @description e.g. `fields[2].options`, `chains[<id>].condition`, `audience`. */
            path: string;
        };
        /** @enum {string} */
        PunchDirection: "IN" | "OUT";
        /** @description The biometric export file as text (see the import operation for the format). */
        PunchImportInput: {
            /** @description The file content: `employee code, timestamp, in/out` per line (at most 20 000 lines). */
            csv: string;
        };
        /** @description What an import did. Bad lines are reported by line number and code only. */
        PunchImportResult: {
            /**
             * Format: int64
             * @description Valid lines that were already stored (re-imported file).
             */
            duplicates: number;
            errors: components["schemas"]["LineError"][];
            /**
             * Format: int64
             * @description New punches stored.
             */
            imported: number;
            /**
             * Format: int64
             * @description Valid lines (stored now or already stored before).
             */
            valid_lines: number;
        };
        /** @description A punch entered by hand. */
        PunchInput: {
            direction: components["schemas"]["PunchDirection"];
            /** Format: uuid */
            employee_id: string;
            /** @description Why it was entered by hand, 3–300 characters (T-0149). Never written to the audit log. */
            note?: string | null;
            punched_at: components["schemas"]["Timestamp"];
        };
        PunchPage: {
            items: components["schemas"]["PunchRecord"][];
            page: components["schemas"]["PageInfo"];
        };
        PunchRecord: {
            created_at: components["schemas"]["Timestamp"];
            direction: components["schemas"]["PunchDirection"];
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            id: string;
            /** @description The note of a punch entered by hand (T-0149). Always sent. */
            note?: string | null;
            punched_at: components["schemas"]["Timestamp"];
            /** Format: uuid */
            recorded_by_membership_id: string | null;
            source: components["schemas"]["PunchSource"];
        };
        /** @enum {string} */
        PunchSource: "MANUAL" | "IMPORT";
        /** @description A qualification of an employee. */
        Qualification: {
            country: string | null;
            expires_on: null | components["schemas"]["CivilDate"];
            /** Format: uuid */
            id: string;
            institution: string | null;
            level: components["schemas"]["QualificationLevel"];
            obtained_on: null | components["schemas"]["CivilDate"];
            subject: string;
        };
        /** @description The writable fields of a qualification (create and full replace). */
        QualificationInput: {
            /** @description ISO 3166-1 alpha-3. */
            country?: string | null;
            /** @description When a licence ends; not before `obtained_on`. */
            expires_on?: null | components["schemas"]["CivilDate"];
            /** @description 1–200 characters. */
            institution?: string | null;
            level: components["schemas"]["QualificationLevel"];
            /** @description Not in the future. */
            obtained_on?: null | components["schemas"]["CivilDate"];
            /** @description What was studied or licensed, 1–200 characters. */
            subject: string;
        };
        /** @enum {string} */
        QualificationLevel: "SECONDARY" | "DIPLOMA" | "BACHELOR" | "HIGHER_DIPLOMA" | "MASTER" | "DOCTORATE" | "PROFESSIONAL_LICENSE" | "TRAINING" | "OTHER";
        /** @description An employee's qualifications, latest first (without a date last). */
        QualificationList: {
            items: components["schemas"]["Qualification"][];
        };
        /**
         * @description The unit of a line's quantity.
         * @enum {string}
         */
        QuantityUnit: "DAYS" | "DAYS_X100";
        ReachChange: {
            code: string;
            from: components["schemas"]["GrantReach"];
            to: components["schemas"]["GrantReach"];
        };
        /** @description Recalculate a draft, optionally with new terms. */
        RecalculateInput: {
            last_working_day?: components["schemas"]["CivilDate"] | null;
            termination_type?: components["schemas"]["TerminationType"] | null;
        };
        /** @description A civil date from a document. The Gregorian value always; the Hijri value as written when calendar_source is HIJRI, null otherwise. */
        RecordedDate: {
            calendar_source: components["schemas"]["CalendarSource"];
            gregorian: components["schemas"]["CivilDate"];
            hijri: null | components["schemas"]["HijriDate"];
        };
        /** @description The reports the caller may open (the report menu). */
        ReportCatalog: {
            items: components["schemas"]["ReportCode"][];
        };
        /**
         * @description The reports, as stable English codes.
         * @enum {string}
         */
        ReportCode: "HEADCOUNT" | "ATTENDANCE" | "LEAVE" | "PAYROLL" | "EXPIRING_DOCUMENTS" | "EOS_LIABILITY" | "LOANS" | "DISCIPLINE";
        /** @description An employee as a report row shows him (never an identity number). */
        ReportEmployee: {
            employee_code: string;
            full_name_ar: string;
            full_name_en: string;
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            org_unit_id: string | null;
            org_unit_name_ar: string | null;
            org_unit_name_en: string | null;
        };
        /**
         * @description Groups the employee's picker.
         * @enum {string}
         */
        RequestCategory: "PEOPLE" | "TIME" | "FINANCE" | "SERVICES" | "OTHER";
        /** @description A request with its steps snapshot and full history (oldest first). */
        RequestDetail: {
            /**
             * @description The form answers by field key (T-0147). Only for the requester, the deciders of this request and holders
             *     of `approvals.request.read` covering the subject; null for anyone else and when there are none.
             */
            answers: Record<string, never> | null;
            /**
             * @description The waiting step is yours to decide now (`decideRequest`): it waits for you, for somebody whose delegate you
             *     are today, or for a role you hold that covers the subject (T-0206). False for every other reader.
             */
            can_decide?: boolean;
            /**
             * @description You may remind him now (`remindRequestApprover`): `approvals.request.read` covers the subject, the
             *     request waits for somebody else and no reminder went out today.
             */
            can_remind?: boolean;
            /**
             * @description Amounts were left out of `request.facts`: the reader is no party to this request and lacks the
             *     right to see pay, loans or penalties (T-0206).
             */
            facts_withheld?: boolean;
            /** @description The field definitions of `form_version` (labels in both languages); empty without a form. */
            form_fields: components["schemas"]["FormField"][];
            /**
             * Format: int32
             * @description The form version the request was submitted with; null when the type has no form.
             */
            form_version: number | null;
            history: components["schemas"]["HistoryEntry"][];
            /** @description When the approver was last reminded; null = never (T-0206). */
            last_reminded_at?: null | components["schemas"]["Timestamp"];
            request: components["schemas"]["ApprovalRequest"];
            steps: components["schemas"]["StepSpec"][];
        };
        RequestForm: {
            fields: components["schemas"]["FormField"][];
            published_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            request_type_id: string;
            status: components["schemas"]["FormStatus"];
            /** @description Null for a draft that is not stored yet. */
            updated_at: components["schemas"]["Timestamp"] | null;
            /** Format: int32 */
            version: number;
        };
        /** @description The draft fields (full replace), at most 30. */
        RequestFormInput: {
            fields: components["schemas"]["FormField"][];
        };
        /** @description One request of the list of all requests. No facts and no answers: amounts are read on the request itself. */
        RequestOverviewItem: {
            /** @description The person it waits for; null when it waits for a role, for nobody, or he has no employee record. */
            assignee: null | components["schemas"]["EmployeeRef"];
            /** Format: uuid */
            assignee_membership_id: string | null;
            /** @description The role it waits for, with its name. */
            assignee_role_code: string | null;
            assignee_role_name_ar: string | null;
            assignee_role_name_en: string | null;
            /** @description You may remind him now: it waits for somebody else and no reminder went out today. */
            can_remind?: boolean;
            /**
             * Format: int32
             * @description The active step (1-based) while IN_APPROVAL, of `step_count`.
             */
            current_step: number | null;
            decided_at: null | components["schemas"]["Timestamp"];
            /** Format: uuid */
            id: string;
            /** @description When the approver was last reminded; null = never (T-0206). */
            last_reminded_at?: null | components["schemas"]["Timestamp"];
            /** @description It still waits and the time limit has passed. */
            overdue: boolean;
            request_type_code: string;
            request_type_name_ar: string;
            request_type_name_en: string;
            /** @description Who sent it; null when he has no employee record. */
            requester: null | components["schemas"]["EmployeeRef"];
            status: components["schemas"]["RequestStatus"];
            /** Format: int32 */
            step_count: number;
            /** @description The time limit of this step; null without one. */
            step_due_at: null | components["schemas"]["Timestamp"];
            /** @description The employee the request is about. Null for a payroll run (it is about nobody: show who sent it) and when the subject is not an employee. */
            subject: null | components["schemas"]["EmployeeRef"];
            submitted_at: components["schemas"]["Timestamp"];
            /** @description Since when it waits for this person or role; null when it waits for nobody. */
            waiting_since: null | components["schemas"]["Timestamp"];
        };
        RequestOverviewPage: {
            /** @description Newest first. */
            items: components["schemas"]["RequestOverviewItem"][];
            page: components["schemas"]["PageInfo"];
            /**
             * Format: int64
             * @description How many requests fit the filter, all pages together: only those the reader may see.
             */
            total: number;
        };
        RequestPage: {
            items: components["schemas"]["ApprovalRequest"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description A reminder that was sent. */
        RequestReminder: {
            /**
             * Format: int64
             * @description How many people were told: 1 for a person, more when the request waits for a role.
             */
            recipient_count: number;
            /** Format: uuid */
            request_id: string;
            sent_at: components["schemas"]["Timestamp"];
        };
        /** @enum {string} */
        RequestStatus: "IN_APPROVAL" | "APPROVED" | "REJECTED" | "RETURNED" | "CANCELLED";
        /**
         * @description Starter templates (spec 10 §8.4).
         * @enum {string}
         */
        RequestTemplate: "GENERAL_HR" | "EXPENSE_CLAIM" | "SHIFT_CHANGE" | "TRAINING";
        RequestType: {
            after_approval: components["schemas"]["AfterApproval"];
            audience: components["schemas"]["Audience"];
            category: components["schemas"]["RequestCategory"];
            /**
             * Format: int32
             * @description Active chains.
             */
            chains_count: number;
            code: string;
            created_at: components["schemas"]["Timestamp"];
            description_ar: string | null;
            description_en: string | null;
            /** @description false = stopped: no new submissions; open requests continue. */
            enabled: boolean;
            /**
             * Format: int32
             * @description Fields of the published form (0 without one).
             */
            fields_count: number;
            /** @description An unpublished form draft exists (the designer's "unpublished changes" bar). */
            has_draft_form: boolean;
            /** Format: uuid */
            id: string;
            lifecycle: components["schemas"]["TypeLifecycle"];
            module: string | null;
            name_ar: string;
            name_en: string;
            /** @description No blocking publish-check error (the list's ⚠ when false). */
            publishable: boolean;
            /**
             * Format: int32
             * @description The form version employees fill; null = never published (or a type without a form).
             */
            published_form_version: number | null;
            reference_prefix: string | null;
            requester_can_cancel: boolean;
            submit_limit: components["schemas"]["SubmitLimit"];
            submit_mode: components["schemas"]["SubmitMode"];
            updated_at: components["schemas"]["Timestamp"];
        };
        /**
         * @description A new request type. Without `code` (the designer): the server generates `c_` + 8 characters and the type
         *     starts as a DRAFT with a fallback chain (HR admin); `template` or `copy_from_id` fill it.
         *     With `code` (integrations): created PUBLISHED without a form, as before.
         */
        RequestTypeInput: {
            /** @description Default PEOPLE (or the template's). */
            category?: null | components["schemas"]["RequestCategory"];
            /** @description `^[a-z][a-z0-9_.]{0,62}$`, unique in the company, never changes. Omit in the designer. */
            code?: string | null;
            /**
             * Format: uuid
             * @description Copy settings, chains and the latest form of this type (designer only).
             */
            copy_from_id?: string | null;
            /** @description Shown above the form; up to 300 characters. */
            description_ar?: string | null;
            /** @description Shown above the form; up to 300 characters. */
            description_en?: string | null;
            /** @description Default true. */
            enabled?: boolean | null;
            /** @description Owning module of a built-in type (`leave`, `loans` …); omit for a company-defined type. */
            module?: string | null;
            /** @description 1–200 characters, unique in the company. */
            name_ar: string;
            /** @description 1–200 characters, unique in the company. */
            name_en: string;
            /** @description Default BOTH. */
            submit_mode?: null | components["schemas"]["SubmitMode"];
            /** @description Start from a starter template (designer only). */
            template?: null | components["schemas"]["RequestTemplate"];
        };
        /** @description Every request type of the company (a bounded configuration list: always one page). */
        RequestTypePage: {
            items: components["schemas"]["RequestType"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description The editable fields of a request type (full replace). */
        RequestTypeUpdate: {
            /** @description Omit to keep. */
            category?: null | components["schemas"]["RequestCategory"];
            /** @description Omit to keep; empty clears it. */
            description_ar?: string | null;
            /** @description Omit to keep; empty clears it. */
            description_en?: string | null;
            enabled: boolean;
            name_ar: string;
            name_en: string;
            /** @description 2–6 Latin capitals; omit to keep, empty clears it. */
            reference_prefix?: string | null;
            /** @description Omit to keep. */
            requester_can_cancel?: boolean | null;
            /** @description Omit to keep. */
            submit_limit?: null | components["schemas"]["SubmitLimit"];
            submit_mode: components["schemas"]["SubmitMode"];
        };
        /** @description A new plan for the free balance: `installment_count` OR `monthly_amount`, from `from_month`. */
        RescheduleInput: {
            /** @description `YYYY-MM`, not before the current month or a locked payroll month. */
            from_month: string;
            /** Format: int32 */
            installment_count?: number | null;
            monthly_amount?: components["schemas"]["Money"] | null;
            /** @description 10–300 characters; stays under RLS, never logged. */
            reason: string;
            /** Format: int32 */
            schedule_version: number;
        };
        ReschedulePlanInput: {
            from_month: string;
            /** Format: int32 */
            installment_count?: number | null;
            monthly_amount?: components["schemas"]["Money"] | null;
        };
        ReschedulePreview: {
            after: components["schemas"]["PlannedInstallment"][];
            before: components["schemas"]["LoanInstallment"][];
            checks: components["schemas"]["EligibilityCheck"][];
            free_balance: components["schemas"]["Money"];
            ok: boolean;
        };
        /**
         * @description From `min_years` of service on (or only when the service EXCEEDS `min_years`, with
         *     `exceeding`), `numerator / denominator` of the award is paid.
         */
        ResignationTier: {
            /** Format: int64 */
            denominator: number;
            /**
             * @description true: the tier applies only when the service is MORE than `min_years` (Art. 85: two thirds
             *     for more than 5 years). Default false (`min_years` or more). T-0128.
             * @default false
             */
            exceeding: boolean;
            /** Format: int64 */
            min_years: number;
            /** Format: int64 */
            numerator: number;
        };
        RestoreDefaultsInput: {
            /** Format: int32 */
            expected_version: number;
        };
        ResubmitInput: {
            /** @description Corrected form answers (T-0147), validated against the request's own form version; omit to keep. Files: name those that stay and the new `unsent` ones; the others are removed. */
            answers?: Record<string, never> | null;
            /** @description Up to 2000 characters. */
            comment?: string | null;
            /** @description New facts of a company-defined type; omit to keep the current ones. Ignored for a built-in type: its facts come from the record. */
            facts?: Record<string, never> | null;
        };
        /** @description Record the return of an assignment. */
        ReturnInput: {
            /** @description Which of the accessories handed over did not come back. */
            accessories_missing?: string[] | null;
            /** @description LOST = not given back; DAMAGED = the asset goes to maintenance. */
            condition: components["schemas"]["Condition"];
            /** @description Up to 500 characters. */
            note?: string | null;
            /** @description On or after the assignment date, not after today. */
            returned_on: components["schemas"]["CivilDate"];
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
        RoleCreateInput: {
            /** @description Start with the grants of this role (not `owner`). */
            copy_from_role_code?: string | null;
            /** @description 0-300 characters. */
            description_ar?: string | null;
            /** @description 0-300 characters. */
            description_en?: string | null;
            /** @description 1-100 characters after trimming. */
            name_ar: string;
            /** @description 1-100 characters after trimming. */
            name_en: string;
            template?: null | components["schemas"]["RoleTemplate"];
        };
        RoleGrant: {
            code: string;
            reach: components["schemas"]["GrantReach"];
        };
        RoleGrantsChange: {
            added: components["schemas"]["RoleGrant"][];
            reach_changed: components["schemas"]["ReachChange"][];
            removed: string[];
            role: components["schemas"]["RoleView"];
        };
        RoleGrantsInput: {
            /**
             * Format: int32
             * @description The `version` the editor read.
             */
            expected_version: number;
            /** @description The complete new set (at most one entry per code). */
            grants: components["schemas"]["RoleGrant"][];
            /** @description Optional, 0-300 characters; stored in the audit row. */
            reason?: string | null;
        };
        RoleListResponse: {
            /** @description Default roles first (owner, hr_admin, hr_officer, manager, employee), then others by code. */
            roles: components["schemas"]["RoleView"][];
        };
        /**
         * @description Starter template of a new role (spec 06 §8.3): READ_ONLY = every read code + every report ·
         *     BRANCH_SUPERVISOR · ATTENDANCE_OFFICER · PAYROLL_MAKER (no lock, no bank file). All at ASSIGNED.
         * @enum {string}
         */
        RoleTemplate: "READ_ONLY" | "BRANCH_SUPERVISOR" | "ATTENDANCE_OFFICER" | "PAYROLL_MAKER";
        /** @description Only the fields sent change; a description sent as null is cleared. */
        RoleUpdateInput: {
            description_ar?: string | null;
            description_en?: string | null;
            name_ar?: string | null;
            name_en?: string | null;
        };
        /** @description A role of the company with the permission codes it grants. */
        RoleView: {
            /** @description Stable code, e.g. `owner`, `hr_admin`. */
            code: string;
            created_at: components["schemas"]["Timestamp"];
            /** @description The creator's employee record (T-0140); null when unknown or not an employee. */
            created_by: null | components["schemas"]["EmployeeRef"];
            /**
             * Format: uuid
             * @description Who created the role; null for the default roles and roles made before T-0145.
             */
            created_by_membership_id: string | null;
            /** @description A default role whose grants the company changed (badge "changed"; restore-defaults is offered). */
            customized: boolean;
            description_ar: string | null;
            description_en: string | null;
            /** @description Sorted by code. */
            grants: components["schemas"]["RoleGrant"][];
            /** Format: uuid */
            id: string;
            /** @description A default role (cannot be deleted or renamed). */
            is_system: boolean;
            name_ar: string;
            name_en: string;
            /**
             * @description Permission codes added to the system after the role's grants were last saved, and not granted
             *     (custom and changed default roles only; empty otherwise). Saving the grants marks them reviewed.
             */
            new_codes: string[];
            /** @description Sorted permission codes. */
            permissions: string[];
            /**
             * Format: int64
             * @description Users (memberships, any status) holding the role.
             */
            user_count: number;
            /**
             * Format: int32
             * @description Grows by one on every grants change; send it back as `expected_version`.
             */
            version: number;
        };
        Roster: {
            /**
             * Format: int64
             * @description Draft changes in the range and filter (all pages; 0 without include_drafts).
             */
            draft_changes: number;
            /** Format: int64 */
            draft_employees: number;
            from: components["schemas"]["CivilDate"];
            items: components["schemas"]["RosterRow"][];
            page: components["schemas"]["PageInfo"];
            to: components["schemas"]["CivilDate"];
        };
        RosterAssignment: {
            change_reason: string | null;
            /** Format: uuid */
            drafted_by_membership_id: string | null;
            effective_from: components["schemas"]["CivilDate"];
            effective_to: null | components["schemas"]["CivilDate"];
            /** Format: uuid */
            employee_id: string | null;
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["ShiftAssignmentKind"];
            note: string | null;
            /** Format: uuid */
            org_unit_id: string | null;
            /** Format: uuid */
            publish_batch_id: string | null;
            published_at: null | components["schemas"]["Timestamp"];
            /** Format: uuid */
            published_by_membership_id: string | null;
            rest_day: boolean;
            /** Format: uuid */
            shift_id: string | null;
            status: components["schemas"]["ShiftAssignmentStatus"];
            weekdays: number[] | null;
        };
        /** @description A schedule change for some employees or one org unit (with sub-units), as a DRAFT. */
        RosterChangeInput: {
            /** @description Required when `from` is before today (1–300 characters). */
            change_reason?: string | null;
            /** @description 1–3 periods on every applicable day (an ad-hoc pattern). */
            custom_periods?: components["schemas"]["CustomPeriodInput"][] | null;
            /** @description 1–500 employees; or `org_unit_id` (STANDING only). */
            employee_ids?: string[] | null;
            from: components["schemas"]["CivilDate"];
            kind: components["schemas"]["ShiftAssignmentKind"];
            /** @description 0–200 characters, shown to the employee. No personal data. */
            note?: string | null;
            /** Format: uuid */
            org_unit_id?: string | null;
            /** @description Overlapping draft temporaries are deleted; a newer published temporary wins over an older one. */
            replace_overlaps?: boolean | null;
            /** @description TEMPORARY only - the dates become rest days. */
            rest_day?: boolean | null;
            /**
             * Format: uuid
             * @description An active pattern; or `custom_periods` / `rest_day` (TEMPORARY only).
             */
            shift_id?: string | null;
            /** @description Required for TEMPORARY (at most 366 days); STANDING - omit for open-ended. */
            to?: null | components["schemas"]["CivilDate"];
            /** @description TEMPORARY only - ISO weekdays the change applies on (default all). */
            weekdays?: number[] | null;
        };
        RosterChangeResult: {
            items: components["schemas"]["RosterAssignment"][];
        };
        RosterDiscardResult: {
            /** Format: int64 */
            discarded: number;
        };
        /** @description The draft change of one date. */
        RosterDraft: {
            /** Format: uuid */
            assignment_id: string;
            kind: components["schemas"]["ShiftAssignmentKind"];
            rest_day: boolean;
            /** Format: uuid */
            shift_id: string | null;
        };
        RosterExport: {
            /** @description The file text (UTF-8 with BOM, CRLF line ends). */
            content: string;
            /** @description `text/csv`. */
            content_type: string;
            file_name: string;
            /** Format: int64 */
            row_count: number;
        };
        RosterPublishInput: {
            employee_ids?: string[] | null;
            from: components["schemas"]["CivilDate"];
            /** Format: uuid */
            legal_entity_id?: string | null;
            /** @description Default true (and only when the setting `time.notify_on_publish` is on). */
            notify?: boolean | null;
            /** Format: uuid */
            org_unit_id?: string | null;
            /** Format: uuid */
            shift_id?: string | null;
            to: components["schemas"]["CivilDate"];
        };
        RosterPublishPreview: {
            changes: components["schemas"]["RosterAssignment"][];
            /**
             * Format: int64
             * @description Distinct employees affected (an org-unit change counts its unit's employees in reach).
             */
            employees: number;
            warnings: components["schemas"]["RosterPublishWarning"][];
        };
        RosterPublishResult: {
            /** Format: uuid */
            batch_id: string;
            /** Format: int64 */
            notified: number;
            /** Format: int64 */
            published: number;
        };
        RosterPublishWarning: {
            code: components["schemas"]["PatternWarningCode"];
            /** @description The day (weekly codes - the first day of the week). */
            date: components["schemas"]["CivilDate"];
            /** Format: uuid */
            employee_id: string;
        };
        RosterRow: {
            days: components["schemas"]["ScheduleDay"][];
            employee_code: string;
            /** Format: uuid */
            employee_id: string;
            full_name_ar: string;
            full_name_en: string;
        };
        /** @description The draft changes that overlap `from..=to` (at most 62 days) of the employees in the filter and the caller's reach. */
        RosterScopeInput: {
            employee_ids?: string[] | null;
            from: components["schemas"]["CivilDate"];
            /** Format: uuid */
            legal_entity_id?: string | null;
            /** Format: uuid */
            org_unit_id?: string | null;
            /** Format: uuid */
            shift_id?: string | null;
            to: components["schemas"]["CivilDate"];
        };
        RosterUnpublishInput: {
            assignment_ids: string[];
        };
        RosterUnpublishResult: {
            /** Format: int64 */
            unpublished: number;
        };
        /** @description One item of a run over all its payslips. */
        RunColumn: {
            /** @description The sum over the run. */
            amount: components["schemas"]["Money"];
            /** @description The line code. An employee's cell is the sum of his payslip `lines` with this `code` and `kind`. */
            code: string;
            /**
             * Format: int64
             * @description Payslips with this item.
             */
            employee_count: number;
            kind: components["schemas"]["LineKind"];
            /** @description The printed name, as on the payslip PDF. Two codes may carry the same name: never merge them. */
            name_ar: string;
            /** @description As `name_ar`, in English (the Arabic name when there is no English one). */
            name_en: string;
        };
        /**
         * @description The named items of a run (T-0180). The amounts of kind EARNING add up exactly to the run's
         *     `gross_total`, DEDUCTION to `deduction_total`, EMPLOYER to `employer_contribution_total`.
         */
        RunColumns: {
            /**
             * @description Earnings, then deductions, then the employer's share; in each the system's own lines first, the
             *     others in payslip order.
             */
            columns: components["schemas"]["RunColumn"][];
            /** Format: uuid */
            run_id: string;
        };
        /** @description This run against the same legal entity's run of the previous month. */
        RunComparison: {
            current_net_total: components["schemas"]["Money"];
            /** @description Every employee of either run, changed ones first (largest absolute difference), then by code. */
            items: components["schemas"]["ComparisonItem"][];
            /** @description The printed name of every code in `changed_codes`, by code. Always sent. */
            names?: components["schemas"]["PayComponentName"][];
            net_difference: components["schemas"]["Money"];
            /** @description `YYYY-MM` of the previous month. */
            previous_month: string;
            previous_net_total: components["schemas"]["Money"];
            /**
             * Format: uuid
             * @description Null when the previous month has no run (every employee is NEW).
             */
            previous_run_id: string | null;
            /** Format: uuid */
            run_id: string;
        };
        /** @description The same entry for several employees of the run. */
        RunEntriesInput: {
            amount?: components["schemas"]["Money"] | null;
            /** @description As in RunEntryInput. */
            code?: string | null;
            /**
             * Format: int32
             * @description ADDITION / DEDUCTION: work days for each employee instead of an amount, as in RunEntryInput.
             */
            days?: number | null;
            /**
             * @description 1–500 employees paid by this run; a repeated one counts once. 400 `employee_ids` REQUIRED (an
             *     empty list) or TOO_MANY; `employee_ids[n]` NOT_IN_RUN for every person the run does not pay.
             */
            employee_ids: string[];
            /**
             * Format: uuid
             * @description One UUID per opened form for the whole call, sent again with every retry: the entries are stored
             *     once, and a repeat answers with them (also when the run has closed since). The key with other
             *     content or other employees, for another run, or when one of the entries was deleted since: 409
             *     `idempotency_key` KEY_REUSED.
             */
            idempotency_key?: string | null;
            kind: components["schemas"]["EntryKind"];
            /** @description As in RunEntryInput. */
            name_ar?: string | null;
            /** @description As in RunEntryInput. */
            name_en?: string | null;
            /** @description As in RunEntryInput; stored with each entry. */
            note?: string | null;
            /**
             * Format: int32
             * @description OVERTIME: 1–20000 minutes for each employee.
             */
            overtime_minutes?: number | null;
        };
        /** @description A one-off entry of an employee in a run. */
        RunEntry: {
            amount: components["schemas"]["Money"] | null;
            code: string;
            created_at: components["schemas"]["Timestamp"];
            /**
             * Format: int32
             * @description ADDITION / DEDUCTION in work days (T-0198d); `code` is then WORK_DAYS_ADDED or
             *     WORK_DAYS_DEDUCTED. Not sent for any other entry.
             */
            days?: number | null;
            /** Format: uuid */
            employee_id: string;
            /**
             * Format: int64
             * @description Files of this entry that can be opened or are still being checked (`/v1/files`, owner type
             *     `payroll_run_entry`).
             */
            file_count: number;
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["EntryKind"];
            /** @description The free name as saved with this entry. Not sent for a listed type or OVERTIME. */
            name_ar?: string | null;
            /** @description The English name. Not sent when there is none. */
            name_en?: string | null;
            note: string | null;
            /**
             * Format: int32
             * @description OVERTIME: the minutes; otherwise null.
             */
            overtime_minutes: number | null;
            /** Format: uuid */
            run_id: string;
            /**
             * Format: int64
             * @description Files of this entry that nobody can open: refused as harmful, or the check could not be done
             *     (T-0222). They are not in `file_count`; the list of the files says which is which.
             */
            unusable_file_count?: number;
            /**
             * Format: int32
             * @description Grows by one on every change; sent back as `expected_version`.
             */
            version?: number;
        };
        /** @description A new one-off entry. */
        RunEntryInput: {
            amount?: components["schemas"]["Money"] | null;
            /**
             * @description A listed type (e.g. BONUS, TRAFFIC_FINE) or the code of a remembered name (see
             *     `/v1/payroll/entry-names`; unknown: `code` NOT_FOUND, no longer used: NAME_STOPPED). Not together with `name_ar`. Without
             *     both the entry is the "other" type of its kind, which needs a note. A code that the calculation
             *     writes itself (ABSENCE, LATE, …) is refused: `code` RESERVED_CODE. Ignored for OVERTIME.
             */
            code?: string | null;
            /**
             * Format: int32
             * @description Work days to add (ADDITION) or to take off (DEDUCTION) instead of an amount (T-0198d): whole
             *     days, 1–31. Each calculation turns them into money at the daily wage (monthly wage / 30). Without
             *     `amount`, `code` and names; the note is required. Not for OVERTIME.
             */
            days?: number | null;
            /**
             * Format: uuid
             * @description An employee paid by this run (the run's legal entity, employed in its month).
             */
            employee_id: string;
            /**
             * Format: uuid
             * @description A UUID that the client makes once per opened form and sends again with every retry: the entry is
             *     stored once, and a repeat answers with the entry that is already there (also when the run has
             *     closed since). The key with other content, for another run or of an entry that was deleted since:
             *     409 `idempotency_key` KEY_REUSED. Optional; without it every request is a new entry.
             */
            idempotency_key?: string | null;
            kind: components["schemas"]["EntryKind"];
            /**
             * @description A free name in any language instead of `code`: 1–60 characters with a letter or a digit. It is
             *     printed in the run, the payslip and the reports, and the company remembers it: a spelling variant
             *     (spaces, letter forms, diacritics, upper or lower case) finds the same name, and the name of a
             *     listed type finds that type. Refused with RESERVED_NAME: the name of a line that the calculation
             *     writes itself (absence, lateness, loan, insurance, …); with NAME_STOPPED: a name the company stopped
             *     using. Not for OVERTIME.
             */
            name_ar?: string | null;
            /**
             * @description The English name that goes with `name_ar`, same limits. Optional: without it the Arabic name is
             *     shown everywhere. A name remembered with an English name keeps that one.
             */
            name_en?: string | null;
            /**
             * @description For HR only, up to 500 characters: never on a payslip. Required for OTHER_ADDITION,
             *     OTHER_DEDUCTION and an entry in `days` (`note` REQUIRED).
             */
            note?: string | null;
            /**
             * Format: int32
             * @description OVERTIME: 1–20000 minutes.
             */
            overtime_minutes?: number | null;
        };
        RunEntryList: {
            /** @description Oldest first. */
            items: components["schemas"]["RunEntry"][];
        };
        /**
         * @description A change of one entry of an open run. Employee and kind stay: delete the entry and add another for
         *     that. What is not sent stays as it is.
         */
        RunEntryUpdate: {
            amount?: components["schemas"]["Money"] | null;
            /**
             * @description ADDITION / DEDUCTION: another listed type or remembered name, as in RunEntryInput. Not together with
             *     `name_ar`.
             */
            code?: string | null;
            /**
             * Format: int32
             * @description ADDITION / DEDUCTION: the new number of work days. An entry with an amount becomes one in days, and
             *     its type or name goes. Not together with `amount`.
             */
            days?: number | null;
            /**
             * Format: int32
             * @description The `version` of the entry that the person saw.
             */
            expected_version: number;
            /** @description ADDITION / DEDUCTION: another free name, as in RunEntryInput. */
            name_ar?: string | null;
            /** @description The English name that goes with `name_ar`; only together with it. */
            name_en?: string | null;
            /** @description The new note, up to 500 characters; an empty one removes it, where none is required. */
            note?: string | null;
            /**
             * Format: int32
             * @description OVERTIME: the new minutes, 1–20000.
             */
            overtime_minutes?: number | null;
        };
        /** @enum {string} */
        RunStatus: "DRAFT" | "CALCULATED" | "REVIEWED" | "APPROVED" | "LOCKED";
        /** @description One person's resolved schedule of one date. */
        ScheduleDay: {
            /**
             * Format: uuid
             * @description The person's own assignment that applies (null for org unit / default).
             */
            assignment_id: string | null;
            /** Format: int32 */
            check_in_opens_before: number | null;
            /** Format: int32 */
            color: number | null;
            date: components["schemas"]["CivilDate"];
            draft: null | components["schemas"]["RosterDraft"];
            /** @description Exempt from punching (not judged). */
            exempt: boolean;
            holiday: boolean;
            /** Format: int32 */
            late_grace_minutes: number | null;
            /** @description Approved leave. */
            leave: boolean;
            leave_type_code: string | null;
            /** @description The assignment's note for the employee. */
            note: string | null;
            /** Format: int32 */
            open_required_minutes: number | null;
            pattern_kind: null | components["schemas"]["PatternKind"];
            /** @description Null for an ad-hoc pattern (custom times) or no schedule. */
            pattern_name_ar: string | null;
            pattern_name_en: string | null;
            periods: components["schemas"]["PatternPeriod"][];
            /** @description Ramadan reduced hours apply. */
            ramadan: boolean;
            /** @description Weekly rest of the pattern, or a temporary rest day. */
            rest_day: boolean;
            /** Format: uuid */
            shift_id: string | null;
            source: components["schemas"]["ScheduleSource"];
            temporary: boolean;
        };
        /**
         * @description Where the day's schedule comes from (precedence order).
         * @enum {string}
         */
        ScheduleSource: "TEMPORARY" | "STANDING" | "ORG_UNIT" | "COMPANY_DEFAULT" | "NONE";
        /**
         * @description The data a role assignment applies to: ALL = the whole company · LEGAL_ENTITY = one legal
         *     entity and its people · ORG_UNIT = one org unit and the units below · TEAM = the holder's
         *     reports (manager chain) · SELF = the holder's own data.
         * @enum {string}
         */
        ScopeKind: "ALL" | "LEGAL_ENTITY" | "ORG_UNIT" | "TEAM" | "SELF";
        /** @description Completed service, calendar years / months / days (hire date … last working day). */
        ServicePeriod: {
            /** Format: int32 */
            days: number;
            /** Format: int32 */
            months: number;
            /** Format: int32 */
            years: number;
        };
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
             * @description The caller's effective permission codes in the current company, sorted (T-0140; the same source
             *     as `getEffectivePermissions` for the own membership). A convenience for the menu only: the
             *     server still checks every call.
             */
            permissions: string[];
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
        /** @description The user who made a change (from the audit log). Names come from his employee record. */
        SettingChanger: {
            /** @description Null when the user is not linked to an employee. */
            display_name_ar: string | null;
            display_name_en: string | null;
            /** Format: uuid */
            membership_id: string;
        };
        /**
         * @description Screen group of a setting.
         * @enum {string}
         */
        SettingGroup: "GENERAL" | "DATES" | "WORK_DAYS" | "SECURITY" | "LEAVE" | "TODAY" | "PAYROLL" | "ALERTS" | "DISCIPLINE" | "ATTENDANCE" | "SETUP" | "LOANS";
        SettingsHub: {
            /** @description Only the sections the caller may read, in display order. */
            sections: components["schemas"]["HubSection"][];
        };
        /**
         * @description A card of the settings hub (spec 08 §2.1).
         * @enum {string}
         */
        SettingsSection: "COMPANY" | "ORG" | "POSITIONS" | "GENERAL" | "CALENDAR" | "PATTERNS" | "ATTENDANCE" | "LEAVE" | "PAYROLL" | "PAY_COMPONENTS" | "EOS" | "LOANS" | "REQUEST_TYPES" | "DISCIPLINE" | "LETTERS" | "CUSTODY" | "USERS" | "ROLES" | "SECURITY" | "ALERTS" | "AUDIT";
        SettingsSetup: {
            /** @description The setting `setup.checklist_hidden`. */
            hidden: boolean;
            /** @description Only the steps whose section the caller may read, in order. */
            steps: components["schemas"]["SetupStepStatus"][];
        };
        /** @description One company setting. `value` and `default_value` have the JSON shape named by `value_type`. */
        SettingView: {
            /** @description True when the caller may change this key (its group's change permission, T-0146). */
            can_change: boolean;
            /** @description Time of the latest audited change of this key; null when never changed. */
            changed_at: null | components["schemas"]["Timestamp"];
            /** @description Who made the latest change; null when never changed or changed by the system. */
            changed_by: null | components["schemas"]["SettingChanger"];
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
        /**
         * @description A partial payment settles the LAST installments first (FEWER_INSTALLMENTS) or lowers every remaining one (SMALLER_INSTALLMENTS).
         * @enum {string}
         */
        SettleEffect: "FEWER_INSTALLMENTS" | "SMALLER_INSTALLMENTS";
        /** @description An early payment made outside the system. Omit the whole body for today's behaviour (the whole free balance, no payment record). */
        SettleInput: {
            /** @description Omit for the whole free balance; at least one installment. */
            amount?: components["schemas"]["Money"] | null;
            /**
             * Format: uuid
             * @description The approved SETTLE request this payment answers.
             */
            change_request_id?: string | null;
            effect?: components["schemas"]["SettleEffect"] | null;
            method: components["schemas"]["PayoutMethod"];
            note?: string | null;
            paid_on: components["schemas"]["CivilDate"];
            reference?: string | null;
            /** Format: int32 */
            schedule_version: number;
        };
        /** @description A settlement. */
        Settlement: {
            /** Format: uuid */
            approval_request_id: string | null;
            award_amount: components["schemas"]["Money"];
            /** @description The fraction applied ("1/1", "1/3", "0/1", …). */
            award_fraction: string;
            calculated_at: components["schemas"]["Timestamp"];
            confirmed_at: components["schemas"]["Timestamp"] | null;
            created_at: components["schemas"]["Timestamp"];
            /** @description The un-returned custody of the employee (oldest first) and what HR charges for each. */
            custody: components["schemas"]["CustodyItem"][];
            /** @description Sum of the custody charges, deducted by this settlement. */
            custody_deduction: components["schemas"]["Money"];
            /** @description Why un-returned, uncharged custody is waived (set by HR, audited); null = not waived. */
            custody_override_reason: string | null;
            /** Format: uuid */
            employee_id: string;
            /** @description The Art. 84 award before any reduction. */
            full_award: components["schemas"]["Money"];
            /** Format: uuid */
            id: string;
            last_working_day: components["schemas"]["CivilDate"];
            /**
             * Format: int64
             * @description Unused annual leave on the last working day, hundredths of a day.
             */
            leave_days_x100: number;
            leave_encashment: components["schemas"]["Money"];
            lines: components["schemas"]["EosLine"][];
            /**
             * @description Information only (spec 13 §7, T-0163): the part of `loan_deduction` the settlement covers
             *     (award + leave encashment − custody deduction, at least 0). Changes no amount.
             */
            loan_covered: components["schemas"]["Money"];
            /** @description Outstanding loans deducted by this settlement. */
            loan_deduction: components["schemas"]["Money"];
            /**
             * @description Information only (spec 13 §7, T-0163): the loan balance the settlement does not cover
             *     (`loan_deduction` − `loan_covered`; > 0 exactly when the net is negative because of loans).
             *     Recovery is outside the system; confirmation stays manual.
             */
            loan_uncovered: components["schemas"]["Money"];
            /** @description Installments a calculated payroll run already holds (deducted by that run, not here). */
            loans_in_payroll: components["schemas"]["Money"];
            /**
             * @description award + leave encashment − loan deduction − custody deduction (may be negative: the employee
             *     owes the rest; see `loan_uncovered`).
             */
            net_amount: components["schemas"]["Money"];
            note: string | null;
            /** @description The rules version used. */
            rules_effective_from: components["schemas"]["CivilDate"];
            service: components["schemas"]["ServicePeriod"];
            /**
             * Format: int32
             * @description Hire date … last working day, inclusive.
             */
            service_days: number;
            status: components["schemas"]["SettlementStatus"];
            submitted_at: components["schemas"]["Timestamp"] | null;
            termination_type: components["schemas"]["TerminationType"];
            /** @description Monthly wage the award is based on (the rules' `wage_components` of the last contract). */
            wage_base: components["schemas"]["Money"];
            /**
             * @description NO_CONTRACT, NET_NEGATIVE, LOANS_IN_PAYROLL, RULES_NEED_VERIFICATION, NO_ANNUAL_LEAVE_TYPE,
             *     CUSTODY_OUTSTANDING (blocks sending), CUSTODY_WAIVED, LOANS_CHANGED, CUSTODY_CHANGED.
             */
            warnings: string[];
        };
        /** @description How HR resolves the un-returned custody of a draft settlement. Replaces the previous resolution. */
        SettlementCustodyInput: {
            /** @description Items deducted from the settlement at the value HR enters (at most 100). */
            charges?: components["schemas"]["CustodyCharge"][];
            /**
             * @description Required to send the settlement while an item is neither returned nor charged: why it may be
             *     waived (10–1000 characters). Audited.
             */
            override_reason?: string | null;
        };
        /**
         * @description Everything the web needs to render (and print to PDF) the settlement: the settlement, who it is
         *     for and the employer. Rendering stays in the client.
         */
        SettlementDocument: {
            employee: components["schemas"]["DocumentEmployee"];
            generated_on: components["schemas"]["CivilDate"];
            /** @description True until the settlement is CONFIRMED: print it as a draft. */
            is_draft: boolean;
            legal_entity: components["schemas"]["DocumentEntity"];
            settlement: components["schemas"]["Settlement"];
        };
        /** @description A new settlement draft. */
        SettlementInput: {
            /** Format: uuid */
            employee_id: string;
            /** @description On or after the hire date. */
            last_working_day: components["schemas"]["CivilDate"];
            /** @description Up to 500 characters. */
            note?: string | null;
            termination_type: components["schemas"]["TerminationType"];
        };
        SettlementPage: {
            items: components["schemas"]["Settlement"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @enum {string} */
        SettlementStatus: "DRAFT" | "PENDING_APPROVAL" | "CONFIRMED" | "CANCELLED";
        /**
         * @description A step of the company setup checklist (spec 08 §3), in order.
         * @enum {string}
         */
        SetupStep: "COMPANY_PROFILE" | "WORK_WEEK" | "HOLIDAYS" | "ORG_STRUCTURE" | "DEFAULT_PATTERN" | "LEAVE_TYPES" | "PAY_COMPONENTS" | "USERS_AND_ROLES" | "ADMIN_MFA";
        SetupStepStatus: {
            /** @description Computed from the company's data, never ticked by hand. */
            done: boolean;
            section: components["schemas"]["SettingsSection"];
            step: components["schemas"]["SetupStep"];
        };
        /**
         * @description Where payroll takes attendance from (payroll follows it from T-0149 part 3 on).
         * @enum {string}
         */
        SheetAttendanceSource: "CONFIRMED_SHEET" | "LIVE" | "NONE";
        /** @description The sheet after it was confirmed or reopened. */
        SheetChange: {
            at: components["schemas"]["Timestamp"];
            status: components["schemas"]["SheetStatus"];
            /**
             * Format: int32
             * @description The last confirmed version.
             */
            version_no: number;
        };
        /** @description Confirm the sheet as it was read. */
        SheetConfirmInput: {
            /** @description The `facts_key` of the sheet. */
            facts_key: string;
            /** @description 3–300 characters; only with `without_effect`. */
            reason?: string | null;
            /** @description A month without any punch, confirmed with no effect on pay. Needs `reason`. */
            without_effect?: boolean;
        };
        /** @description Rows and people of the sheet in reach. People left out count only in `employees` and `excluded`. */
        SheetCounts: {
            /**
             * Format: int64
             * @description Open rows of this type; the same for the next five.
             */
            absence: number;
            /** Format: int64 */
            clear: number;
            /** Format: int64 */
            correction_pending: number;
            /**
             * Format: int64
             * @description Open rows whose earlier decision ended because the day changed.
             */
            day_changed_items: number;
            /** Format: int64 */
            employees: number;
            /** Format: int64 */
            excluded: number;
            /** Format: int64 */
            leave_pending: number;
            /** Format: int64 */
            missing_punch: number;
            /**
             * Format: int64
             * @description Open rows that must be decided before confirming.
             */
            must_items: number;
            /**
             * Format: int64
             * @description People with at least one open row.
             */
            needs_decision: number;
            /** Format: int64 */
            no_pattern: number;
            /**
             * Format: int64
             * @description Open rows of group DECIDE.
             */
            open_items: number;
            /** Format: int64 */
            overtime: number;
            /**
             * Format: int64
             * @description Every row of group POLICY, waived or not.
             */
            policy: number;
        };
        /** @description One day as the sheet counts it, with the decisions applied. */
        SheetDayValue: {
            /** @description ABSENT only: the day is paid. */
            absence_excused: boolean;
            check_in: components["schemas"]["Timestamp"] | null;
            check_out: components["schemas"]["Timestamp"] | null;
            /** Format: int64 */
            early_leave_minutes: number;
            /** Format: int64 */
            late_minutes: number;
            /** @description ON_LEAVE only. */
            leave_type_code: string | null;
            /** @description The late, early-leave and short minutes are not deducted. */
            minutes_waived: boolean;
            missing_punch: boolean;
            /** Format: int64 */
            overtime_accepted_minutes: number;
            /** Format: int64 */
            overtime_refused_minutes: number;
            /**
             * Format: int64
             * @description Nobody accepted or refused them yet; only on a difference.
             */
            overtime_waiting_minutes: number;
            /** Format: int64 */
            short_minutes: number;
            status: components["schemas"]["DayStatus"];
        };
        /** @description A decision in force. */
        SheetDecision: {
            /**
             * Format: int64
             * @description ACCEPTED only.
             */
            accepted_minutes: number | null;
            decided_at: components["schemas"]["Timestamp"];
            /** @description Null when the user has no employee record. */
            decided_by: components["schemas"]["EmployeeRef"] | null;
            decision: components["schemas"]["SheetDecisionCode"];
            /** Format: uuid */
            id: string;
            reason: string | null;
        };
        /**
         * @description ABSENCE and LEAVE_PENDING rows take CONFIRMED or EXCUSED; MISSING_PUNCH takes KEPT; OVERTIME takes ACCEPTED or REFUSED; NO_PATTERN takes NOT_A_WORK_DAY; POLICY takes WAIVED. CORRECTION_PENDING is decided in its approval request.
         * @enum {string}
         */
        SheetDecisionCode: "CONFIRMED" | "EXCUSED" | "KEPT" | "ACCEPTED" | "REFUSED" | "NOT_A_WORK_DAY" | "WAIVED";
        /** @description One decision. */
        SheetDecisionInput: {
            /**
             * Format: int64
             * @description Required with ACCEPTED (1 to the computed minutes); not allowed with any other decision.
             */
            accepted_minutes?: number | null;
            decision: components["schemas"]["SheetDecisionCode"];
            /** Format: uuid */
            employee_id: string;
            /** @description The `facts_key` of the row. */
            facts_key: string;
            /** @description 3–300 characters; required with EXCUSED, REFUSED, NOT_A_WORK_DAY, WAIVED and when only a part of the overtime is accepted. The employee sees it. */
            reason?: string | null;
            work_date: components["schemas"]["CivilDate"];
        };
        /**
         * @description Whether the decision was stored.
         * @enum {string}
         */
        SheetDecisionOutcome: "SAVED" | "REFUSED";
        /** @description The result of one decision. */
        SheetDecisionResult: {
            /** @description REFUSED only. */
            code: components["schemas"]["SheetRefusalCode"] | null;
            decision: components["schemas"]["SheetDecisionCode"];
            /**
             * Format: uuid
             * @description SAVED only; use it to undo.
             */
            decision_id: string | null;
            /** Format: uuid */
            employee_id: string;
            outcome: components["schemas"]["SheetDecisionOutcome"];
            work_date: components["schemas"]["CivilDate"];
        };
        /** @description Decisions to save. */
        SheetDecisionsInput: {
            /** @description 1–200. */
            decisions: components["schemas"]["SheetDecisionInput"][];
        };
        /** @description The result of each decision, in the order sent. */
        SheetDecisionsResult: {
            /** Format: int64 */
            refused: number;
            results: components["schemas"]["SheetDecisionResult"][];
            /** Format: int64 */
            saved: number;
        };
        /**
         * @description UNSET = the company has not chosen (deducts nothing); NONE = no deduction; MINUTE_RATE = the wage of the minutes.
         * @enum {string}
         */
        SheetDeductionRule: "UNSET" | "NONE" | "MINUTE_RATE";
        /** @description A day that changed after its sheet was confirmed. */
        SheetDifference: {
            /** @description ADDED only (`YYYY-MM`). */
            added_to_month: string | null;
            after: components["schemas"]["SheetDayValue"];
            /** @description More is deducted, or less overtime is paid, than before. Never select it in bulk. */
            against_employee: boolean;
            /** @description The day as it was confirmed or settled last; null when it did not enter the confirmed sheet. */
            before: components["schemas"]["SheetDayValue"] | null;
            cause: components["schemas"]["SheetDifferenceCause"];
            created_at: components["schemas"]["Timestamp"];
            decided_at: components["schemas"]["Timestamp"] | null;
            /** @description Null when it waits, when the system closed it, or when the user has no employee record. */
            decided_by: components["schemas"]["EmployeeRef"] | null;
            employee: components["schemas"]["EmployeeRef"];
            /** @description The facts this difference shows; sent back with the decision. */
            facts_key: string;
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            legal_entity_id: string;
            /** @description The month of the confirmed sheet (`YYYY-MM`). */
            month: string;
            /** @description The caller's own day: he cannot decide it (the account owner may). */
            own_record: boolean;
            reason: string | null;
            status: components["schemas"]["SheetDifferenceStatus"];
            /** @description PENDING only: the salary month that ADD would use (`YYYY-MM`); null when there is none. */
            target_month: string | null;
            work_date: components["schemas"]["CivilDate"];
        };
        /** @enum {string} */
        SheetDifferenceAction: "ADD" | "IGNORE" | "SETTLE_OUTSIDE";
        /**
         * @description PUNCH, CORRECTION, LEAVE, HOLIDAY = a late fact; AFTER_CLOSE = a day (or a week that ended) after the closing day; EXCLUSION = a day of a person who was left out of the sheet; EMPLOYMENT = his hire date or the end of his service changed, so a day is now outside his service (`after.status` NOT_EMPLOYED) or inside it.
         * @enum {string}
         */
        SheetDifferenceCause: "PUNCH" | "CORRECTION" | "LEAVE" | "HOLIDAY" | "AFTER_CLOSE" | "EXCLUSION" | "EMPLOYMENT";
        /** @description Differences about people in reach. */
        SheetDifferenceCounts: {
            /**
             * Format: int64
             * @description Differences of earlier months added to this sheet.
             */
            added: number;
            /**
             * Format: int64
             * @description Differences of earlier months of this legal entity that wait for a decision. They must be decided before confirming.
             */
            earlier: number;
            /**
             * Format: int64
             * @description Days of this sheet that changed after it was confirmed and wait.
             */
            since_confirmed: number;
        };
        /** @description The decision on one difference. */
        SheetDifferenceInput: {
            /**
             * Format: int64
             * @description Required with ADD when `after.overtime_waiting_minutes` is above 0 (0 to those minutes); not allowed otherwise.
             */
            accepted_minutes?: number | null;
            action: components["schemas"]["SheetDifferenceAction"];
            /** @description The `facts_key` of the difference. */
            facts_key: string;
            /** @description 3–300 characters; required with IGNORE and SETTLE_OUTSIDE, and with ADD when not all waiting overtime is accepted. The employee may see it. */
            reason?: string | null;
        };
        /** @description A page of differences. */
        SheetDifferencePage: {
            items: components["schemas"]["SheetDifference"][];
            page: components["schemas"]["PageInfo"];
            /**
             * Format: int64
             * @description Differences that match the filter, on every page.
             */
            total: number;
        };
        /**
         * @description ONE_BY_ONE = a difference against the employee is decided one at a time; OFF = never taken back through pay.
         * @enum {string}
         */
        SheetDifferenceRecovery: "ONE_BY_ONE" | "OFF";
        /**
         * @description VOID = the day went back to what was paid, or its sheet was reopened.
         * @enum {string}
         */
        SheetDifferenceStatus: "PENDING" | "ADDED" | "IGNORED" | "SETTLED_OUTSIDE" | "VOID";
        /** @description One person on the sheet. */
        SheetEmployee: {
            /** @description Set when his days here begin inside the month (he was hired, or moved from another legal entity). */
            employed_from: components["schemas"]["CivilDate"] | null;
            /** @description Set when his days here end inside the month (he left, or moved to another legal entity). */
            employed_to: components["schemas"]["CivilDate"] | null;
            employee: components["schemas"]["EmployeeRef"];
            exclusion: components["schemas"]["SheetExclusion"] | null;
            /** Format: int64 */
            open_items: number;
            /** Format: uuid */
            org_unit_id: string | null;
            /** @description The caller himself. */
            own_record: boolean;
            state: components["schemas"]["SheetEmployeeState"];
            totals: components["schemas"]["SheetTotals"];
        };
        /** @description A page of people. */
        SheetEmployeePage: {
            items: components["schemas"]["SheetEmployee"][];
            page: components["schemas"]["PageInfo"];
        };
        /**
         * @description NEEDS_DECISION = at least one open row; CLEAR = none; EXCLUDED = left out of the sheet.
         * @enum {string}
         */
        SheetEmployeeState: "NEEDS_DECISION" | "CLEAR" | "EXCLUDED";
        /** @description One entry of the history. */
        SheetEvent: {
            /** @description Null when the user has no employee record. */
            actor: components["schemas"]["EmployeeRef"] | null;
            at: components["schemas"]["Timestamp"];
            /** @description The last day that version judged. */
            closed_through: components["schemas"]["CivilDate"] | null;
            kind: components["schemas"]["SheetEventKind"];
            /** @description Why it was reopened, or confirmed without effect. */
            reason: string | null;
            /**
             * Format: int32
             * @description Null on TEAM_REVIEWED; the same for the next one.
             */
            version_no: number | null;
            /** @description Confirmed with no effect on pay. */
            without_effect: boolean;
        };
        /** @enum {string} */
        SheetEventKind: "CONFIRMED" | "REOPENED" | "TEAM_REVIEWED";
        /** @description Why a person is left out. */
        SheetExclusion: {
            excluded_at: components["schemas"]["Timestamp"];
            /** @description Null when the user has no employee record. */
            excluded_by: components["schemas"]["EmployeeRef"] | null;
            reason: string;
        };
        /** @description Leave a person out of the sheet. */
        SheetExclusionInput: {
            /** @description 3–300 characters; the employee sees it. */
            reason: string;
        };
        SheetHistory: {
            items: components["schemas"]["SheetEvent"][];
        };
        /** @description One day of one person that needs a look. */
        SheetItem: {
            /** @description On an ABSENCE row: a punch outside the allowed time. */
            check_in: components["schemas"]["Timestamp"] | null;
            check_out: components["schemas"]["Timestamp"] | null;
            correction: components["schemas"]["SheetPendingCorrection"] | null;
            /** @description An earlier decision on this row ended because the day changed after it. */
            day_changed: boolean;
            /** @description WEEKEND or HOLIDAY on an overtime row = worked on a rest day or public holiday. */
            day_status: components["schemas"]["DayStatus"];
            /** @description The decision in force. */
            decision: components["schemas"]["SheetDecision"] | null;
            /**
             * Format: int64
             * @description Minutes company policy deducts for this day, before the monthly late allowance; 0 when nothing is deducted or the day is waived.
             */
            deducted_minutes: number;
            /** Format: int64 */
            early_leave_minutes: number;
            employee: components["schemas"]["EmployeeRef"];
            /** @description The facts the row shows; send it back with the decision. Opaque. */
            facts_key: string;
            group: components["schemas"]["SheetItemGroup"];
            /** Format: int64 */
            late_minutes: number;
            leave: components["schemas"]["SheetPendingLeave"] | null;
            /** @description The sheet cannot be confirmed while the row is open. */
            must_decide: boolean;
            /** @description The manager's answer; null on the caller's own row. */
            opinion: components["schemas"]["SheetOpinion"] | null;
            overtime: components["schemas"]["SheetOvertime"] | null;
            /** @description The caller's own day: he cannot decide it (the account owner may). */
            own_record: boolean;
            /** Format: uuid */
            shift_id: string | null;
            /** Format: int64 */
            short_minutes: number;
            state: components["schemas"]["SheetItemState"];
            type: components["schemas"]["SheetItemType"];
            work_date: components["schemas"]["CivilDate"];
        };
        /**
         * @description DECIDE = needs a decision; POLICY = settled by company policy (may be waived).
         * @enum {string}
         */
        SheetItemGroup: "DECIDE" | "POLICY";
        /** @description A page of rows. */
        SheetItemPage: {
            items: components["schemas"]["SheetItem"][];
            page: components["schemas"]["PageInfo"];
            /**
             * Format: int64
             * @description Rows that match the filter, on every page.
             */
            total: number;
        };
        /**
         * @description OPEN = waits; DECIDED = a decision in force; SETTLED = settled without one.
         * @enum {string}
         */
        SheetItemState: "OPEN" | "DECIDED" | "SETTLED";
        /**
         * @description LEAVE_PENDING = an absent day that a leave request waiting for approval covers; POLICY = late, early leave or short hours.
         * @enum {string}
         */
        SheetItemType: "ABSENCE" | "LEAVE_PENDING" | "MISSING_PUNCH" | "OVERTIME" | "CORRECTION_PENDING" | "NO_PATTERN" | "POLICY";
        /**
         * @description WARN = confirming is allowed with a warning; STOP = it is refused.
         * @enum {string}
         */
        SheetOpenExceptionsRule: "WARN" | "STOP";
        /** @description The manager's answer. */
        SheetOpinion: {
            given_at: components["schemas"]["Timestamp"];
            /** @description Null when the user has no employee record. */
            given_by: components["schemas"]["EmployeeRef"] | null;
            note: string | null;
            opinion: components["schemas"]["SheetOpinionCode"];
        };
        /**
         * @description Absence = DID_NOT_ATTEND or WORKED_OR_EXCUSED; overtime = ASSIGNED or NOT_ASSIGNED.
         * @enum {string}
         */
        SheetOpinionCode: "DID_NOT_ATTEND" | "WORKED_OR_EXCUSED" | "ASSIGNED" | "NOT_ASSIGNED";
        /** @description The manager's answer on one day. */
        SheetOpinionInput: {
            /** Format: uuid */
            employee_id: string;
            /** @description 1–300 characters; never shown to the employee. */
            note?: string | null;
            opinion: components["schemas"]["SheetOpinionCode"];
            work_date: components["schemas"]["CivilDate"];
        };
        /** @description The overtime of a day. */
        SheetOvertime: {
            /** @description The work pattern accepts them without a decision; they can be refused. */
            accepted_by_pattern: boolean;
            /**
             * Format: int64
             * @description Minutes of this person accepted by decisions in the calendar year of the sheet.
             */
            accepted_this_year_minutes: number;
            /**
             * Format: int64
             * @description Computed minutes.
             */
            minutes: number;
            /**
             * Format: int64
             * @description Work above the daily cap of the pattern.
             */
            over_cap_minutes: number;
        };
        /**
         * @description The pay run of the sheet's entity and month (the furthest one): NONE, DRAFT, CALCULATED, SENT (with the approver), APPROVED, LOCKED. From SENT on the sheet cannot be reopened.
         * @enum {string}
         */
        SheetPayRunState: "NONE" | "DRAFT" | "CALCULATED" | "SENT" | "APPROVED" | "LOCKED";
        /** @description A correction request that waits for a decision. */
        SheetPendingCorrection: {
            /** Format: uuid */
            approval_request_id: string | null;
            check_in_at: components["schemas"]["Timestamp"] | null;
            check_out_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            id: string;
        };
        /** @description A leave request that waits for approval and covers the day. */
        SheetPendingLeave: {
            /** Format: uuid */
            approval_request_id: string | null;
            /** Format: uuid */
            leave_request_id: string;
            leave_type_code: string;
        };
        /** @description The company settings the sheet follows (spec ux/15 §8). Change them with `updateCompanySettings`. */
        SheetPolicy: {
            attendance_source: components["schemas"]["SheetAttendanceSource"];
            /**
             * Format: int32
             * @description 20–28; null = the end of the month.
             */
            close_day: number | null;
            difference_recovery: components["schemas"]["SheetDifferenceRecovery"];
            early_leave_deduction: components["schemas"]["SheetDeductionRule"];
            /**
             * Format: int64
             * @description Late minutes a month that are never deducted.
             */
            late_allowance_minutes: number;
            /** @description Never UNSET. */
            late_deduction: components["schemas"]["SheetDeductionRule"];
            /**
             * Format: int64
             * @description Late minutes of a day are rounded down to this step; 0 = not rounded.
             */
            late_rounding_minutes: number;
            /** @description UNSET or NONE. */
            missing_punch_deduction: components["schemas"]["SheetDeductionRule"];
            open_exceptions: components["schemas"]["SheetOpenExceptionsRule"];
            short_hours_deduction: components["schemas"]["SheetDeductionRule"];
        };
        /**
         * @description NOT_FOUND = not on this sheet; NOT_APPLICABLE = the day has no such row; DUPLICATE = the same row twice in one call.
         * @enum {string}
         */
        SheetRefusalCode: "NOT_FOUND" | "OUT_OF_REACH" | "OWN_RECORD" | "DAY_CHANGED" | "ALREADY_DECIDED" | "NOT_APPLICABLE" | "REASON_REQUIRED" | "INVALID_REASON" | "INVALID_MINUTES" | "DUPLICATE";
        /** @description Open a confirmed sheet again. */
        SheetReopenInput: {
            /** @description 10–300 characters. */
            reason: string;
        };
        /**
         * @description OPEN = days are computed live and may be decided; CONFIRMED = stored with a version.
         * @enum {string}
         */
        SheetStatus: "OPEN" | "CONFIRMED";
        /** @description A day on which the device may have been down. */
        SheetSuspiciousDay: {
            date: components["schemas"]["CivilDate"];
            /**
             * Format: int64
             * @description People with a work day.
             */
            scheduled: number;
            /** Format: int64 */
            without_punch: number;
        };
        /** @description Whether a manager reviewed his team. */
        SheetTeamReview: {
            /**
             * Format: int64
             * @description His direct reports on the sheet.
             */
            employee_count: number;
            manager: components["schemas"]["EmployeeRef"];
            reviewed_at: components["schemas"]["Timestamp"] | null;
        };
        /** @description The recorded review. */
        SheetTeamReviewResult: {
            /**
             * Format: int64
             * @description People on the sheet the caller reaches as a reviewer, without himself.
             */
            employee_count: number;
            reviewed_at: components["schemas"]["Timestamp"];
        };
        /** @description One person's judged days. A minute is counted once: an absent day has only the absence, a day with a missing punch has no early leave and no short hours. */
        SheetTotals: {
            /**
             * Format: int64
             * @description Without the excused days.
             */
            absent_days: number;
            /** Format: int64 */
            early_leave_minutes: number;
            /**
             * Format: int64
             * @description Absent days decided EXCUSED.
             */
            excused_days: number;
            /**
             * Format: int64
             * @description Without the waived days; the same for early leave and short hours.
             */
            late_minutes: number;
            /** Format: int64 */
            leave_days: number;
            /** Format: int64 */
            missing_punch_days: number;
            /**
             * Format: int64
             * @description Accepted by a decision or by the work pattern.
             */
            overtime_accepted_minutes: number;
            /** Format: int64 */
            overtime_refused_minutes: number;
            /** Format: int64 */
            overtime_waiting_minutes: number;
            /** Format: int64 */
            present_days: number;
            /** Format: int64 */
            scheduled_days: number;
            /** Format: int64 */
            short_minutes: number;
            /** Format: int64 */
            waived_minutes: number;
        };
        Shift: {
            active: boolean;
            code: string;
            /** @description `HH:MM`, local Saudi time. */
            end_time: string;
            /** Format: int32 */
            grace_minutes: number;
            /** Format: uuid */
            id: string;
            is_default: boolean;
            name_ar: string;
            name_en: string;
            /** @description The shift ends the next day. */
            overnight: boolean;
            /** @description `HH:MM`, local Saudi time. */
            start_time: string;
            /** @description ISO weekdays, ascending. */
            work_days: number[];
        };
        ShiftAssignment: {
            effective_from: components["schemas"]["CivilDate"];
            effective_to: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            employee_id: string | null;
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            org_unit_id: string | null;
            /** Format: uuid */
            shift_id: string;
        };
        /** @description A shift for ONE employee or ONE org unit (with its sub-units). */
        ShiftAssignmentInput: {
            effective_from: components["schemas"]["CivilDate"];
            effective_to?: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            employee_id?: string | null;
            /** Format: uuid */
            org_unit_id?: string | null;
            /** Format: uuid */
            shift_id: string;
        };
        /**
         * @description STANDING = from a date, no end needed; TEMPORARY = a dated range that wins over the standing one.
         * @enum {string}
         */
        ShiftAssignmentKind: "STANDING" | "TEMPORARY";
        ShiftAssignmentList: {
            items: components["schemas"]["ShiftAssignment"][];
        };
        /** @enum {string} */
        ShiftAssignmentStatus: "DRAFT" | "PUBLISHED";
        /** @description The editable part of a shift (also the body of an update: the whole shift). */
        ShiftDetails: {
            active: boolean;
            /** @description Local Saudi time `HH:MM`; at or before `start_time` = the shift ends the next day. */
            end_time: string;
            /**
             * Format: int32
             * @description 0–240: late arrival / early leave within it is not counted.
             */
            grace_minutes: number;
            /** @description The shift of every employee without an assignment (one per company; setting it moves it). */
            is_default: boolean;
            name_ar: string;
            name_en: string;
            /** @description Local Saudi time `HH:MM`. */
            start_time: string;
            /** @description ISO weekdays (1 = Monday … 7 = Sunday) the shift works. */
            work_days: number[];
        };
        /** @description A new shift. */
        ShiftInput: {
            active: boolean;
            /** @description `^[A-Z][A-Z0-9_]{0,30}$`, unique in the company. */
            code: string;
            /** @description Local Saudi time `HH:MM`; at or before `start_time` = the shift ends the next day. */
            end_time: string;
            /**
             * Format: int32
             * @description 0–240: late arrival / early leave within it is not counted.
             */
            grace_minutes: number;
            /** @description The shift of every employee without an assignment (one per company; setting it moves it). */
            is_default: boolean;
            name_ar: string;
            name_en: string;
            /** @description Local Saudi time `HH:MM`. */
            start_time: string;
            /** @description ISO weekdays (1 = Monday … 7 = Sunday) the shift works. */
            work_days: number[];
        };
        ShiftList: {
            items: components["schemas"]["Shift"][];
        };
        /** @description Show the field only when an earlier SINGLE_CHOICE field has this option, or an earlier YES_NO field this value. */
        ShowIf: {
            field_key: string;
            option_code?: string | null;
            yes?: boolean | null;
        };
        /**
         * @description Why an employee is left out of the file.
         * @enum {string}
         */
        SkipReason: "NET_NOT_POSITIVE" | "NO_IBAN" | "NO_ID_NUMBER";
        /** @description The employee's written statement on a recorded violation. */
        StatementInput: {
            /** @description 1–4000 characters. */
            text: string;
        };
        /**
         * @description Who decides a step.
         * @enum {string}
         */
        StepActor: "PERSON" | "ROLE" | "DIRECT_MANAGER" | "DEPARTMENT_HEAD";
        /** @description One step of a chain (stored as JSON in the chain and copied into each request at submit). */
        StepSpec: {
            actor: components["schemas"]["StepActor"];
            /** @description No approver: ESCALATE to HR admin (default) or SKIP the step (never the last step). */
            if_no_actor?: null | components["schemas"]["IfNoActor"];
            /**
             * Format: int32
             * @description DIRECT_MANAGER only, 1–3.
             */
            manager_level?: number | null;
            /**
             * Format: uuid
             * @description PERSON only.
             */
            membership_id?: string | null;
            on_timeout: components["schemas"]["OnTimeout"];
            /** @description ROLE only, e.g. `hr_admin`. */
            role_code?: string | null;
            /**
             * Format: int32
             * @description 0 = no timeout; calendar days, at most 90.
             */
            sla_days: number;
        };
        /** @description A new request. */
        SubmitInput: {
            /**
             * @description Form answers by field key (T-0147), validated against the published form version: 400 `answers.{key}`
             *     REQUIRED / INVALID_VALUE / TOO_LONG / OUT_OF_RANGE; 403 NOT_ELIGIBLE (audience); 409 LIMIT_REACHED.
             *     A company-defined type with a form takes no `facts`: its condition facts come from the answers.
             *     A file that cannot go along: 400 `answers.{key}` NOT_FOUND (not the caller's, removed, already sent),
             *     NOT_UPLOADED, HARMFUL or CHECK_FAILED; one still being checked may. Nothing is sent then, and the files stay.
             */
            answers?: Record<string, never> | null;
            /**
             * Format: uuid
             * @description The owning module's record (e.g. a leave request).
             */
            entity_ref?: string | null;
            /** @description Flat condition facts: text (≤ 200 chars), integers (money in halalas), booleans. No names. */
            facts?: Record<string, never> | null;
            request_type_code: string;
            /**
             * Format: uuid
             * @description The person the request is about; omit for yourself.
             */
            subject_ref?: string | null;
        };
        SubmitLimit: {
            /**
             * Format: int32
             * @description EVERY_N_DAYS only, 1–365.
             */
            days?: number | null;
            kind: components["schemas"]["SubmitLimitKind"];
        };
        /** @enum {string} */
        SubmitLimitKind: "NONE" | "ONE_OPEN" | "EVERY_N_DAYS";
        /**
         * @description Who may submit requests of a type.
         * @enum {string}
         */
        SubmitMode: "SELF" | "ON_BEHALF" | "BOTH";
        /**
         * @description A part of the printed summary. HOME, EMERGENCY and DEPENDANTS need `people.personal.read`. `PERSONAL`: Names, nationality, gender, birth date, mobile. `IDENTITY_NUMBERS`: National ID, iqama and passport number. `JOB`: Company, unit, position, manager, work location, dates of service. `CONTACT`: Work e-mail and phone. `CONTRACT`: The contracts without pay. `PAY`: Salary and allowances of the latest contract, and the IBAN. `DOCUMENTS`: Identity documents with their dates, without numbers.
         * @enum {string}
         */
        SummaryPart: "PERSONAL" | "IDENTITY_NUMBERS" | "JOB" | "CONTACT" | "CONTRACT" | "PAY" | "DOCUMENTS" | "QUALIFICATIONS" | "HOME" | "EMERGENCY" | "DEPENDANTS";
        SwitchRequest: {
            /**
             * Format: uuid
             * @description The company to switch to (one of the user's memberships).
             */
            tenant_id: string;
        };
        /** @description One task. Four people are kept apart (Rule S): `subject` (the employee it is about), `requester`, `creator` (null = the system, then `rule` names the rule) and `assignee` (null while in the pool `pool_role`). */
        Task: {
            actions: components["schemas"]["TaskActions"];
            assignee: components["schemas"]["TaskMember"] | null;
            checklist: components["schemas"]["TaskChecklistItem"][];
            /** Format: int32 */
            checklist_done: number;
            /** Format: int32 */
            checklist_total: number;
            /** @description The reason of a cancel / a close without proof. */
            close_reason: string | null;
            closed_as: components["schemas"]["TaskClosure"] | null;
            closed_at: components["schemas"]["Timestamp"] | null;
            closed_by: components["schemas"]["TaskMember"] | null;
            created_at: components["schemas"]["Timestamp"];
            creator: components["schemas"]["TaskMember"] | null;
            details: string | null;
            due_at: components["schemas"]["Timestamp"] | null;
            due_on: components["schemas"]["CivilDate"] | null;
            due_soon: boolean;
            /** Format: uuid */
            id: string;
            in_pool: boolean;
            last_reminded_at: components["schemas"]["Timestamp"] | null;
            number: string;
            /** Format: int32 */
            overdue_days: number | null;
            pool_role: components["schemas"]["TaskRoleRef"] | null;
            /** @description The results of the earlier steps that led to this task, oldest first. */
            previous_results?: components["schemas"]["TaskResult"][];
            priority: components["schemas"]["TaskPriority"];
            proof_mode: components["schemas"]["TaskProofMode"];
            proof_state: string | null;
            reassign_allowed: boolean;
            record: components["schemas"]["TaskRecordLink"] | null;
            record_summary: components["schemas"]["TaskRecordSummary"] | null;
            requester: components["schemas"]["TaskMember"] | null;
            /** @description The answers by field key; kept as the earlier answer after a reopening. */
            result?: Record<string, never> | null;
            /** @description What closing this task asks for (T-0199); absent = nothing. */
            result_fields?: components["schemas"]["FormField"][];
            /** @description The caller is only told the result (T-0199): number, title, state, times, `closed_by`, `result_fields` and `result`. Every other field is null, 0, false or empty, and `priority`, `source`, `proof_mode` are always NORMAL, MANUAL, SELF. Absent = no. */
            result_only?: boolean;
            rule: components["schemas"]["TaskRuleRef"] | null;
            /** @description The repeat rule of the task's series; absent for a single task. */
            series?: components["schemas"]["TaskSeries"] | null;
            /** Format: uuid */
            series_id: string | null;
            source: components["schemas"]["TaskSource"];
            state: components["schemas"]["TaskState"];
            subject: components["schemas"]["EmployeeRef"] | null;
            /** Format: uuid */
            template_id: string | null;
            title: string;
            title_key: string | null;
            updated_at: components["schemas"]["Timestamp"];
            /** Format: int32 */
            version: number;
            waiting_reason: string | null;
        };
        /** @description `reason` where the action needs one; `version` (optional) refuses with 409 STATE_CHANGED when stale. */
        TaskActionInput: {
            reason?: string | null;
            /** Format: int32 */
            version?: number | null;
        };
        /** @description What the caller may do with the task now (the server checks again on every action). */
        TaskActions: {
            cancel: boolean;
            close_unproven: boolean;
            comment: boolean;
            done: boolean;
            edit: boolean;
            reassign: boolean;
            remind: boolean;
            reopen: boolean;
            start: boolean;
            stop_repeat: boolean;
            take: boolean;
            wait: boolean;
        };
        /**
         * @description PERSON / ROLE (a pool) / SUBJECT_MANAGER (the subject's direct manager) / SUBJECT (the subject himself) / LAST_APPROVER (who approved the request last; rules only) / REQUESTER (who sent the request; rules only).
         * @enum {string}
         */
        TaskAssigneeKind: "PERSON" | "ROLE" | "SUBJECT_MANAGER" | "SUBJECT" | "LAST_APPROVER" | "REQUESTER";
        /** @description Whom the caller may give a task to (D6). */
        TaskAssigneeOptions: {
            people: components["schemas"]["TaskMember"][];
            roles: components["schemas"]["TaskRoleRef"][];
        };
        /** @description PERSON needs `membership_id`, ROLE needs `role_id`; the other kinds need neither. */
        TaskAssigneeSpec: {
            kind: components["schemas"]["TaskAssigneeKind"];
            /** Format: uuid */
            membership_id?: string | null;
            /** Format: uuid */
            role_id?: string | null;
        };
        /** @enum {string} */
        TaskBulkAction: "REASSIGN" | "CHANGE_DUE" | "CANCEL";
        /** @description REASSIGN needs exactly one of `assignee_membership_id` / `pool_role_id`; CHANGE_DUE `due_on`; CANCEL `reason`. */
        TaskBulkInput: {
            action: components["schemas"]["TaskBulkAction"];
            /** Format: uuid */
            assignee_membership_id?: string | null;
            due_on?: components["schemas"]["CivilDate"] | null;
            /** @description 1–100 task ids. */
            ids: string[];
            /** Format: uuid */
            pool_role_id?: string | null;
            reason?: string | null;
        };
        TaskBulkItem: {
            /** @description Why it failed (NOT_FOUND, FORBIDDEN, STATE_CHANGED, NOT_ALLOWED, VALIDATION). */
            code: string | null;
            /** Format: uuid */
            id: string;
            ok: boolean;
        };
        TaskBulkResult: {
            /** Format: int32 */
            failed_count: number;
            items: components["schemas"]["TaskBulkItem"][];
            /** Format: int32 */
            ok_count: number;
        };
        TaskChecklistInput: {
            /** @description The whole list in order, 0–50 items. */
            items: components["schemas"]["TaskChecklistItemInput"][];
        };
        TaskChecklistItem: {
            done: boolean;
            done_at: components["schemas"]["Timestamp"] | null;
            done_by: components["schemas"]["TaskMember"] | null;
            /** Format: uuid */
            id: string;
            /** Format: int32 */
            position: number;
            text: string;
        };
        TaskChecklistItemInput: {
            /**
             * Format: uuid
             * @description An existing item (keeps its tick); omit for a new one.
             */
            id?: string | null;
            text: string;
        };
        TaskChecklistTickInput: {
            done: boolean;
        };
        /**
         * @description How a closed task closed. DONE: PROVEN (its record reached the target state), CHECKLIST, SELF (the assignee's word), UNPROVEN (override with a reason). CANCELLED: MANUAL, SOURCE_CANCELLED, WINDOW_ENDED.
         * @enum {string}
         */
        TaskClosure: "PROVEN" | "CHECKLIST" | "SELF" | "UNPROVEN" | "MANUAL" | "SOURCE_CANCELLED" | "WINDOW_ENDED";
        /** @description A comment; `body` is null once deleted (`deleted`). */
        TaskComment: {
            author: components["schemas"]["TaskMember"];
            body: string | null;
            created_at: components["schemas"]["Timestamp"];
            deleted: boolean;
            edited_at: components["schemas"]["Timestamp"] | null;
            /** Format: uuid */
            id: string;
            mentions: string[];
            own: boolean;
        };
        TaskCommentInput: {
            /** @description 1–2000 characters. */
            body: string;
            /** @description Up to 20 memberships of this company. */
            mentions?: string[];
        };
        TaskCommentPage: {
            items: components["schemas"]["TaskComment"][];
            page: components["schemas"]["PageInfo"];
        };
        TaskCommentUpdateInput: {
            body: string;
        };
        /** @description Closing a task by hand. `result` = the answers by field key, as `result_fields` of the task asks (the answer shapes of FormField); omit it when the task asks for nothing. `reason` is accepted for older clients, not used. */
        TaskDoneInput: {
            reason?: string | null;
            result?: Record<string, never> | null;
            /** Format: int32 */
            version?: number | null;
        };
        /**
         * @description AFTER_EVENT = N days after the event; EVENT_DATE = the record's own date (leave start …) ± N days.
         * @enum {string}
         */
        TaskDueKind: "AFTER_EVENT" | "EVENT_DATE";
        /** @description AFTER_EVENT days 0–365; EVENT_DATE days -365..365 (negative = before the record's date). */
        TaskDueSpec: {
            /** Format: int32 */
            days: number;
            kind: components["schemas"]["TaskDueKind"];
        };
        /** @description One timeline entry. `from_value` / `to_value` hold codes, dates or ids only. */
        TaskEvent: {
            actor: components["schemas"]["TaskMember"] | null;
            at: components["schemas"]["Timestamp"];
            /** @description The person behind `from_value` (taken, reassigned, returned to the pool); absent otherwise. */
            from_person?: components["schemas"]["TaskMember"] | null;
            /** @description The role pool behind `from_value`; absent otherwise. */
            from_role?: components["schemas"]["TaskRoleRef"] | null;
            from_value: string | null;
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["TaskEventKind"];
            reason: string | null;
            rule: components["schemas"]["TaskRuleRef"] | null;
            to_person?: components["schemas"]["TaskMember"] | null;
            to_role?: components["schemas"]["TaskRoleRef"] | null;
            to_value: string | null;
        };
        /** @description A catalog event. `available` false = no module publishes it yet (a later card); its seeded rule stays off. */
        TaskEventDef: {
            available: boolean;
            code: string;
            /** Format: int32 */
            default_due_days: number;
            proof_mode: components["schemas"]["TaskProofMode"];
            proof_state: string | null;
            record_type: components["schemas"]["TaskRecordType"] | null;
            source: components["schemas"]["TaskSource"];
            title_key: string;
        };
        /** @enum {string} */
        TaskEventKind: "CREATED" | "ASSIGNED" | "TAKEN" | "REASSIGNED" | "RETURNED_TO_POOL" | "STARTED" | "WAITING" | "DONE" | "REOPENED" | "CANCELLED" | "CLOSED_UNPROVEN" | "PROOF_RECEIVED" | "DUE_CHANGED" | "EDITED" | "CHECKLIST_TICKED" | "CHECKLIST_UNTICKED" | "CHECKLIST_CHANGED" | "REMINDER_SENT" | "ESCALATED" | "SERIES_STOPPED";
        TaskEventPage: {
            items: components["schemas"]["TaskEvent"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description A task row. `in_pool` = waiting in the role pool `pool_role` (nobody took it). */
        TaskListItem: {
            /** @description Closing this task asks for a result (T-0199); absent = no. */
            asks_result?: boolean;
            assignee: components["schemas"]["TaskMember"] | null;
            /** Format: int32 */
            checklist_done: number;
            /** Format: int32 */
            checklist_total: number;
            closed_as: components["schemas"]["TaskClosure"] | null;
            created_at: components["schemas"]["Timestamp"];
            due_at: components["schemas"]["Timestamp"] | null;
            due_on: components["schemas"]["CivilDate"] | null;
            due_soon: boolean;
            /** Format: uuid */
            id: string;
            in_pool: boolean;
            /** @description `TSK-YYYY-NNNNNN` (shown left-to-right). */
            number: string;
            /**
             * Format: int32
             * @description Calendar days past the due date in the company's timezone (0 = due today); null when not due or closed.
             */
            overdue_days: number | null;
            pool_role: components["schemas"]["TaskRoleRef"] | null;
            priority: components["schemas"]["TaskPriority"];
            proof_mode: components["schemas"]["TaskProofMode"];
            proof_state: string | null;
            record: components["schemas"]["TaskRecordLink"] | null;
            /** @description A row of the view RECEIVED (T-0199): number, title, state and times only. Every other field is null, 0 or false, and `priority`, `source`, `proof_mode` are always NORMAL, MANUAL, SELF. Absent = no. */
            result_only?: boolean;
            /** Format: uuid */
            series_id: string | null;
            source: components["schemas"]["TaskSource"];
            state: components["schemas"]["TaskState"];
            subject: components["schemas"]["EmployeeRef"] | null;
            title: string;
            /** @description Copy key of a seeded automatic title (`tasks.auto.loan_disburse`); the UI renders it when set. */
            title_key: string | null;
            updated_at: components["schemas"]["Timestamp"];
            /** Format: int32 */
            version: number;
            waiting_reason: string | null;
        };
        /** @description A person of this company (a membership) and, when linked, his employee record. */
        TaskMember: {
            employee: components["schemas"]["EmployeeRef"] | null;
            /** Format: uuid */
            membership_id: string;
        };
        TaskPage: {
            items: components["schemas"]["TaskListItem"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @enum {string} */
        TaskPriority: "LOW" | "NORMAL" | "HIGH" | "URGENT";
        /** @description How far the tasks of an approved request are (T-0199). */
        TaskProgress: {
            /**
             * Format: int64
             * @description The opened tasks that are done.
             */
            done: number;
            /**
             * Format: int64
             * @description The tasks the rules have opened so far (a later step counts once it opens). 0 = none.
             */
            total: number;
        };
        /**
         * @description RECORD = closes only when the linked record reaches `proof_state` (Rule P, never by hand); CHECKLIST = closes on the last checklist tick; SELF = the assignee marks it done.
         * @enum {string}
         */
        TaskProofMode: "RECORD" | "CHECKLIST" | "SELF";
        /** @description Exactly one of `assignee_membership_id` / `pool_role_id`; `reason` 0–300 characters. */
        TaskReassignInput: {
            /** Format: uuid */
            assignee_membership_id?: string | null;
            /** Format: uuid */
            pool_role_id?: string | null;
            reason?: string | null;
            /** Format: int32 */
            version?: number | null;
        };
        /** @description One key fact of the linked record (`code` names it for the UI); exactly one value is set. */
        TaskRecordFact: {
            code: string;
            date: components["schemas"]["CivilDate"] | null;
            money: components["schemas"]["Money"] | null;
            text: string | null;
        };
        TaskRecordLink: {
            /** Format: uuid */
            id: string;
            type: components["schemas"]["TaskRecordType"];
        };
        /** @description The linked record as the caller may see it. `access` false = outside the caller's permissions: state, number and facts are null / empty (D3). */
        TaskRecordSummary: {
            access: boolean;
            facts: components["schemas"]["TaskRecordFact"][];
            /** Format: uuid */
            id: string;
            number: string | null;
            state: string | null;
            type: components["schemas"]["TaskRecordType"];
        };
        /**
         * @description The kind of record a task is linked to.
         * @enum {string}
         */
        TaskRecordType: "REQUEST" | "LEAVE_REQUEST" | "LOAN" | "CUSTODY_ASSIGNMENT" | "LETTER" | "VIOLATION" | "PAYROLL_RUN" | "EOS_SETTLEMENT" | "IDENTITY_DOCUMENT" | "EMPLOYEE";
        /** @enum {string} */
        TaskRepeatEnd: "NEVER" | "AFTER_COUNT" | "ON_DATE";
        /** @enum {string} */
        TaskRepeatFrequency: "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY" | "EVERY_N_DAYS";
        /** @description WEEKLY needs `weekdays` (1 = Monday … 7 = Sunday), MONTHLY `month_day` (1–31; short months use their last day), EVERY_N_DAYS `interval_days` (1–365). Ends NEVER (default), AFTER_COUNT (`ends_after` 1–500) or ON_DATE. */
        TaskRepeatInput: {
            ends?: components["schemas"]["TaskRepeatEnd"] | null;
            /** Format: int32 */
            ends_after?: number | null;
            ends_on?: components["schemas"]["CivilDate"] | null;
            frequency: components["schemas"]["TaskRepeatFrequency"];
            /** Format: int32 */
            interval_days?: number | null;
            /** Format: int32 */
            month_day?: number | null;
            weekdays?: number[];
        };
        TaskReport: {
            by_source: components["schemas"]["TaskSourceAverage"][];
            /** Format: int64 */
            closed_unproven: number;
            /** Format: int64 */
            created: number;
            /** Format: int64 */
            done_late: number;
            /** Format: int64 */
            done_on_time: number;
            from: components["schemas"]["CivilDate"];
            /** Format: int64 */
            open_overdue: number;
            to: components["schemas"]["CivilDate"];
            unproven: components["schemas"]["TaskUnprovenRow"][];
        };
        /** @description The result of an earlier step of the same plan (T-0199). */
        TaskResult: {
            closed_at: components["schemas"]["Timestamp"] | null;
            closed_by: components["schemas"]["TaskMember"] | null;
            number: string;
            /** @description The answers by field key. */
            result: Record<string, never>;
            result_fields: components["schemas"]["FormField"][];
            /** Format: uuid */
            task_id: string;
            title: string;
        };
        TaskRoleRef: {
            code: string;
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
        };
        /** @description An automatic task rule. `proof_mode` / `proof_state` are fixed by the event (read-only). */
        TaskRule: {
            condition: components["schemas"]["TaskRuleCondition"] | null;
            enabled: boolean;
            /** Format: int32 */
            escalation_days: number | null;
            /** Format: uuid */
            escalation_role_id: string | null;
            event_code: string;
            /** Format: uuid */
            id: string;
            lines: components["schemas"]["TaskRuleLine"][];
            name_ar: string;
            name_en: string;
            proof_mode: components["schemas"]["TaskProofMode"];
            proof_state: string | null;
            reassign_allowed: boolean;
            seeded: boolean;
            updated_at: components["schemas"]["Timestamp"];
            /** Format: int32 */
            version: number;
        };
        TaskRuleAfter: {
            /**
             * Format: int32
             * @description Index in `lines`, from 0; always a line above this one.
             */
            line: number;
        };
        /** @description Every non-empty part must match (empty = any). `min_amount` applies to events with an amount. */
        TaskRuleCondition: {
            legal_entity_ids?: string[];
            min_amount?: components["schemas"]["Money"] | null;
            org_unit_ids?: string[];
            request_type_codes?: string[];
        };
        /** @description `event_code` from the catalog (fixed on update); 1–20 lines; escalation days 1–60; `version` on update. */
        TaskRuleInput: {
            condition?: components["schemas"]["TaskRuleCondition"] | null;
            enabled?: boolean | null;
            /** Format: int32 */
            escalation_days?: number | null;
            /** Format: uuid */
            escalation_role_id?: string | null;
            event_code: string;
            lines: components["schemas"]["TaskRuleLine"][];
            name_ar: string;
            name_en: string;
            reassign_allowed?: boolean | null;
            /** Format: int32 */
            version?: number | null;
        };
        /** @description One task of a rule (a plan has several). A `template_id` or an inline `title` (3–200). Without `after` the line opens with the event. */
        TaskRuleLine: {
            /** @description This line opens when the task of that earlier line closes as done. */
            after?: components["schemas"]["TaskRuleAfter"] | null;
            assignee: components["schemas"]["TaskAssigneeSpec"];
            /** @description Plans (exit clearance) — an open task of this line blocks sending the settlement (gate in part A3). */
            blocks_settlement?: boolean;
            checklist?: string[];
            /** @description Must hold when the line's turn comes, else the line is skipped. The approval-chain condition (`all` / `any` / `{field, op, value}`) on `request.*`, `employee.*` and, with `after`, `result.*` = the answers of that line's task (a DATE answer as days from the day of closing). */
            condition?: Record<string, never> | null;
            /** @description Plans — create this line only for these contract type codes (empty = any). */
            contract_types?: string[];
            details?: string | null;
            due: components["schemas"]["TaskDueSpec"];
            priority?: components["schemas"]["TaskPriority"] | null;
            /** @description What closing the task asks for (empty = the template's). At most 10 fields, EMPLOYEE not allowed. */
            result_fields?: components["schemas"]["FormField"][];
            /** @description Who is told when the task is done and may read its result (at most 10). */
            result_to?: components["schemas"]["TaskAssigneeSpec"][];
            /** Format: uuid */
            template_id?: string | null;
            /** @description Plans — create this line only for these termination reason codes (empty = any). */
            termination_reasons?: string[];
            title?: string | null;
        };
        TaskRuleList: {
            events: components["schemas"]["TaskEventDef"][];
            items: components["schemas"]["TaskRule"][];
        };
        /**
         * @description The part of the rule's condition that did not match.
         * @enum {string}
         */
        TaskRuleMismatch: "ENTITY" | "ORG_UNIT" | "AMOUNT";
        TaskRuleRef: {
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
        };
        /** @description What one rule did for one event (T-0199). `steps` is empty when the rule did not match. */
        TaskRuleRun: {
            created_at: components["schemas"]["Timestamp"];
            event_code: string;
            /** Format: uuid */
            id: string;
            mismatch: components["schemas"]["TaskRuleMismatch"] | null;
            outcome: components["schemas"]["TaskRuleRunOutcome"];
            rule: components["schemas"]["TaskRuleRef"];
            /**
             * Format: uuid
             * @description The request the event was about.
             */
            source_ref: string;
            steps: components["schemas"]["TaskRuleStep"][];
        };
        /** @enum {string} */
        TaskRuleRunOutcome: "MATCHED" | "NOT_MATCHED";
        TaskRuleRunPage: {
            items: components["schemas"]["TaskRuleRun"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @description One line of the plan of a run. No answers and no names (those are read on the task). */
        TaskRuleStep: {
            /** Format: int32 */
            after_line: number | null;
            at: components["schemas"]["Timestamp"] | null;
            condition: Record<string, never> | null;
            /** Format: int32 */
            line: number;
            note: components["schemas"]["TaskRuleStepNote"] | null;
            outcome: components["schemas"]["TaskRuleStepOutcome"];
            /** Format: uuid */
            task_id: string | null;
            task_number: string | null;
            task_state: components["schemas"]["TaskState"] | null;
            /** @description The title pattern, placeholders not filled in. */
            title: string;
        };
        /**
         * @description ASSIGNEE_FALLBACK = nobody fitted the line, so the HR admin role got the task.
         * @enum {string}
         */
        TaskRuleStepNote: "ASSIGNEE_FALLBACK";
        /**
         * @description OPENED / CONDITION_FALSE / NO_ASSIGNEE / NO_RECORD / NOT_SUPPORTED / SOURCE_CANCELLED (the request was cancelled before the step's turn) / WAITING (the task before it is not closed yet) / NOT_REACHED (the task before it never opened or was cancelled).
         * @enum {string}
         */
        TaskRuleStepOutcome: "OPENED" | "CONDITION_FALSE" | "NO_ASSIGNEE" | "NO_RECORD" | "NOT_SUPPORTED" | "SOURCE_CANCELLED" | "WAITING" | "NOT_REACHED";
        TaskSeries: {
            ends: components["schemas"]["TaskRepeatEnd"];
            /** Format: int32 */
            ends_after: number | null;
            ends_on: components["schemas"]["CivilDate"] | null;
            frequency: components["schemas"]["TaskRepeatFrequency"];
            /** Format: uuid */
            id: string;
            /** Format: int32 */
            interval_days: number | null;
            /** Format: int32 */
            month_day: number | null;
            next_due_on: components["schemas"]["CivilDate"] | null;
            /** Format: int32 */
            occurrences: number;
            stopped_at: components["schemas"]["Timestamp"] | null;
            weekdays: number[];
        };
        /**
         * @description What opened the task (MANUAL = a person; the others = an automatic rule).
         * @enum {string}
         */
        TaskSource: "MANUAL" | "REQUEST" | "LEAVE" | "LOAN" | "CUSTODY" | "LETTER" | "VIOLATION" | "PAYROLL" | "ONBOARDING" | "OFFBOARDING" | "DOCUMENT";
        TaskSourceAverage: {
            /** Format: int64 */
            average_hours: number;
            /** Format: int64 */
            closed: number;
            source: components["schemas"]["TaskSource"];
        };
        /**
         * @description OPEN (new), IN_PROGRESS, WAITING (reason shown), DONE, CANCELLED.
         * @enum {string}
         */
        TaskState: "OPEN" | "IN_PROGRESS" | "WAITING" | "DONE" | "CANCELLED";
        /** @description Open-task counts. `all_*` are null without `tasks.task.read`. `nav_badge` = my overdue + due today. */
        TaskSummary: {
            /** Format: int64 */
            all_open: number | null;
            /** Format: int64 */
            all_overdue: number | null;
            /** Format: int64 */
            all_pool: number | null;
            /** Format: int64 */
            given_open: number;
            /** Format: int64 */
            mine_due_today: number;
            /** Format: int64 */
            mine_open: number;
            /** Format: int64 */
            mine_overdue: number;
            /** Format: int64 */
            mine_pool: number;
            /** Format: int64 */
            nav_badge: number;
        };
        TaskTemplate: {
            archived_at: components["schemas"]["Timestamp"] | null;
            assignee: components["schemas"]["TaskAssigneeSpec"] | null;
            checklist: string[];
            details: string | null;
            /** Format: int32 */
            due_offset_days: number | null;
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
            priority: components["schemas"]["TaskPriority"];
            /** @description What a task of this template asks for when it closes; absent = nothing. */
            result_fields?: components["schemas"]["FormField"][];
            seeded: boolean;
            /** @description Placeholders: {employee}, {record_number}, {date}. */
            title_pattern: string;
            updated_at: components["schemas"]["Timestamp"];
            /** Format: int64 */
            used_by_rules: number;
            /** Format: int64 */
            used_by_tasks: number;
            /** Format: int32 */
            version: number;
        };
        /** @description Names 1–200, title pattern 3–200, details up to 4000, due offset 0–365, checklist 0–50 items. `version` on update. */
        TaskTemplateInput: {
            assignee?: components["schemas"]["TaskAssigneeSpec"] | null;
            checklist?: string[];
            details?: string | null;
            /** Format: int32 */
            due_offset_days?: number | null;
            name_ar: string;
            name_en: string;
            priority?: components["schemas"]["TaskPriority"] | null;
            /** @description At most 10 fields, EMPLOYEE not allowed. */
            result_fields?: components["schemas"]["FormField"][];
            title_pattern: string;
            /** Format: int32 */
            version?: number | null;
        };
        TaskTemplateList: {
            items: components["schemas"]["TaskTemplate"][];
        };
        TaskUnprovenRow: {
            closed_at: components["schemas"]["Timestamp"];
            closed_by: components["schemas"]["TaskMember"] | null;
            number: string;
            reason: string | null;
            /** Format: uuid */
            task_id: string;
            title: string;
        };
        /** @description The whole editable part of a manual task (absent = null); `version` of the task read. */
        TaskUpdateInput: {
            details?: string | null;
            due_at?: components["schemas"]["Timestamp"] | null;
            due_on?: components["schemas"]["CivilDate"] | null;
            priority: components["schemas"]["TaskPriority"];
            title: string;
            /** Format: int32 */
            version: number;
        };
        /** @description The caller's reporting line. */
        TeamList: {
            /** @description By employee code. */
            items: components["schemas"]["EmployeeRef"][];
        };
        /**
         * @description Why the employment ends.
         * @enum {string}
         */
        TerminationType: "CONTRACT_END" | "EMPLOYER_TERMINATION" | "ART_80_DISMISSAL" | "ART_81_EMPLOYEE_EXIT" | "RESIGNATION" | "RETIREMENT" | "DEATH" | "FORCE_MAJEURE";
        /** @description The attendance sheet of one legal entity and month, for the people in the caller's reach. */
        TimeSheet: {
            /** @description The last day this sheet judges (setting `time.sheet_close_day`; default the end of the month). */
            closes_on: components["schemas"]["CivilDate"];
            /** @description The last judged day (at most yesterday and `closes_on`); null when no day is over. */
            computed_to: components["schemas"]["CivilDate"] | null;
            confirmed_at: components["schemas"]["Timestamp"] | null;
            /** @description Null when it is not confirmed, or when the user has no employee record. */
            confirmed_by: components["schemas"]["EmployeeRef"] | null;
            counts: components["schemas"]["SheetCounts"];
            differences: components["schemas"]["SheetDifferenceCounts"];
            /** @description The numbers of the sheet as one text; sent back to confirm it. Null on a confirmed sheet and when the caller does not read everybody on the sheet. */
            facts_key: string | null;
            from: components["schemas"]["CivilDate"];
            /** Format: uuid */
            legal_entity_id: string;
            /** @description `YYYY-MM`. */
            month: string;
            /** @description Days that this sheet judges are not over yet. */
            month_running: boolean;
            /** @description Nobody in reach has a punch or an approved correction in the judged days. */
            no_punches: boolean;
            pay_run_state: components["schemas"]["SheetPayRunState"];
            policy: components["schemas"]["SheetPolicy"];
            /** @description Open again after a confirmation. */
            reopened: boolean;
            status: components["schemas"]["SheetStatus"];
            /** @description Days on which more than half of the scheduled people have no punch. */
            suspicious_days: components["schemas"]["SheetSuspiciousDay"][];
            /** @description One entry per direct manager of the people in reach. A caller who may only review sees his own. */
            team_reviews: components["schemas"]["SheetTeamReview"][];
            /** @description Last day of the month. */
            to: components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description The last confirmed version; null before the first.
             */
            version_no: number | null;
            /** @description Confirmed with no effect on pay. */
            without_effect: boolean;
        };
        TimeSheetList: {
            items: components["schemas"]["TimeSheetListItem"][];
        };
        /** @description One sheet the caller may work on. */
        TimeSheetListItem: {
            /**
             * Format: int64
             * @description People of this sheet in the caller's reach.
             */
            employees: number;
            /** Format: uuid */
            legal_entity_id: string;
            /** @description `YYYY-MM`. */
            month: string;
            name_ar: string;
            name_en: string;
            status: components["schemas"]["SheetStatus"];
        };
        /**
         * Format: date-time
         * @description Instant in UTC, RFC 3339 with milliseconds and Z.
         * @example 2026-12-07T09:00:00.000Z
         */
        Timestamp: string;
        TodaySummary: {
            approvals: components["schemas"]["ApprovalCounts"];
            as_of: components["schemas"]["CivilDate"];
            /**
             * Format: int64
             * @description Null when the company has not enabled birthdays (setting `today.show_birthdays`).
             */
            birthdays_this_week: number | null;
            /**
             * Format: int64
             * @description Fixed-term contracts (latest contract) ending within 90 days.
             */
            contracts_ending_90_days: number;
            documents: components["schemas"]["DocumentCounts"];
            /**
             * Format: int64
             * @description ACTIVE employees in scope.
             */
            headcount: number;
            /** Format: int64 */
            new_hires_this_week: number;
            /**
             * Format: int64
             * @description Employees on approved leave on at least one day of this week.
             */
            on_leave_this_week: number;
            /**
             * Format: int64
             * @description Employees on approved leave today.
             */
            on_leave_today: number;
            /**
             * Format: int64
             * @description Probation periods ending within 30 days.
             */
            probation_ending_30_days: number;
            /**
             * Format: int64
             * @description Your unread notifications — the same number as the bell (`GET /v1/me/notifications/unread-count`).
             *     T-0140: the bell is the one source of alerts; the board no longer counts its own alert rows.
             */
            unread_alerts: number;
            week_end: components["schemas"]["CivilDate"];
            week_start: components["schemas"]["CivilDate"];
        };
        /**
         * @description DRAFT (admins only) → PUBLISHED. A stopped type is `enabled = false`.
         * @enum {string}
         */
        TypeLifecycle: "DRAFT" | "PUBLISHED";
        /** @description Days not paid, or not paid in full, for one reason. */
        UnpaidDays: {
            amount: components["schemas"]["Money"] | null;
            /** Format: int64 */
            days: number;
            reason: components["schemas"]["UnpaidReason"];
            /**
             * Format: int32
             * @description The share of each day that is not paid, in basis points: 10000 = the whole day, 2500 = a sick
             *     day paid at 75 %.
             */
            unpaid_bp: number;
        };
        /**
         * @description Why days of the month are not paid, or not paid in full: JOINED = days before the employee joined in
         *     this month; LEFT = days after he left in this month; NOT_EMPLOYED = days outside the employment of a
         *     payslip calculated before T-0198d, which did not keep whether he joined or left; NO_CONTRACT = no
         *     contract covers the month, the payslip pays nothing; ABSENCE; UNPAID_LEAVE; SICK_LEAVE = sick days
         *     below full pay (Art. 117), one entry per tier.
         * @enum {string}
         */
        UnpaidReason: "JOINED" | "LEFT" | "NOT_EMPLOYED" | "NO_CONTRACT" | "ABSENCE" | "UNPAID_LEAVE" | "SICK_LEAVE";
        UserLink: {
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            membership_id: string | null;
        };
        /** @description Link (or with `null`, unlink) the employee's own user in this company. */
        UserLinkInput: {
            /**
             * Format: uuid
             * @description A membership of this company (`/v1/platform/users`); null removes the link.
             */
            membership_id: string | null;
        };
        /**
         * @description JSON shape of a setting value (STRING_LIST / INTEGER_LIST are arrays).
         * @enum {string}
         */
        ValueType: "STRING" | "INTEGER" | "BOOLEAN" | "STRING_LIST" | "INTEGER_LIST";
        /** @description A recorded violation. */
        Violation: {
            /** @description When the employee confirmed he read the decision. */
            acknowledged_at: components["schemas"]["Timestamp"] | null;
            /**
             * Format: uuid
             * @description `/v1/approvals/requests/{id}`.
             */
            approval_request_id: string | null;
            created_at: components["schemas"]["Timestamp"];
            daily_wage: components["schemas"]["Money"];
            decided_at: components["schemas"]["Timestamp"] | null;
            /**
             * @description PENDING_APPROVAL: the last day the penalty may be imposed (Labour Law Art. 69, R-DP-04: 30 days
             *     after the investigation ends = the later of the statement day and `statement_due_on`). Approving
             *     later is refused (409 DECISION_TOO_LATE); rejecting stays possible. `null` otherwise and for
             *     violations recorded before T-0142.
             */
            decision_due_on: components["schemas"]["CivilDate"] | null;
            /** @description `YYYY-MM`: the first payroll month the approved money penalty may be deducted in. */
            deduct_month: string | null;
            /**
             * @description Deducted so far by locked payroll runs. Labour Law Art. 70 / 93 caps may spread a penalty
             *     over several months (T-0125).
             */
            deducted_amount: components["schemas"]["Money"];
            deducted_at: components["schemas"]["Timestamp"] | null;
            deduction_amount: components["schemas"]["Money"];
            deduction_status: components["schemas"]["DeductionStatus"];
            discovered_on: components["schemas"]["CivilDate"];
            /**
             * @description The money the penalty takes after an objection decision: 0 when ACCEPTED, the reduced amount
             *     when AMENDED, else `deduction_amount`.
             */
            effective_amount: components["schemas"]["Money"];
            /** Format: uuid */
            employee_id: string;
            /** Format: uuid */
            id: string;
            /**
             * @description The investigation (the employee's statement and the findings). `null` when the violation
             *     concerns the caller himself (his membership is linked to the violation's employee): no one
             *     reads the notes on his own violations, HR roles included (T-0136). Every other field stays.
             */
            investigation_notes: string | null;
            /**
             * @description When the employee was notified of the approved penalty (set with the approval: the decision
             *     is published to the employee's self-service). Starts the Art. 68 180-day repeat window.
             */
            notified_at: components["schemas"]["Timestamp"] | null;
            /**
             * @description APPROVED: the last day the employee may object (Labour Law Art. 72: 30 days from `notified_at`,
             *     official holidays not counted). `null` otherwise.
             */
            objection_deadline: components["schemas"]["CivilDate"] | null;
            /**
             * Format: uuid
             * @description `/v1/discipline/objections/{id}` when the employee objected.
             */
            objection_id: string | null;
            objection_status: components["schemas"]["ObjectionStatus"] | null;
            occurred_on: components["schemas"]["CivilDate"];
            /** Format: int32 */
            occurrence: number;
            /** Format: uuid */
            payroll_run_id: string | null;
            /** @description Frozen when recorded. */
            penalty: components["schemas"]["Penalty"];
            /** Format: int32 */
            prior_count: number;
            /** @description The employee's written statement (his defence, Labour Law Art. 71); `null` until he submits one. */
            statement: string | null;
            /**
             * @description The last day of the employee's statement window (company setting
             *     `discipline.statement_window_days`). While it is open and no statement came, the penalty
             *     cannot be approved (409 STATEMENT_WINDOW_OPEN); rejecting stays possible. `null` for
             *     violations recorded before T-0142.
             */
            statement_due_on: components["schemas"]["CivilDate"] | null;
            statement_submitted_at: components["schemas"]["Timestamp"] | null;
            status: components["schemas"]["ViolationStatus"];
            violation_code: string;
            violation_name_ar: string | null;
            violation_name_en: string | null;
            warnings: string[];
        };
        ViolationEvent: {
            /**
             * Format: uuid
             * @description Who did it (a membership of this company); `null` for the system (notices, the daily scan) and
             *     for DECIDED (the deciders are in the approvals request history).
             */
            actor_membership_id: string | null;
            at: components["schemas"]["Timestamp"];
            kind: components["schemas"]["ViolationEventKind"];
            /** @description DECIDED: APPROVED / REJECTED / CANCELLED; OBJECTION_ANSWERED: ACCEPTED / AMENDED / REJECTED. */
            outcome: string | null;
            /** @description STATEMENT_SUBMITTED / OBJECTION_SUBMITTED: the employee's text; OBJECTION_ANSWERED: the company's answer. */
            text: string | null;
        };
        /**
         * @description One step of a violation case.
         * @enum {string}
         */
        ViolationEventKind: "RECORDED" | "CHARGE_NOTIFIED" | "STATEMENT_SUBMITTED" | "DECIDED" | "DECISION_NOTIFIED" | "ACKNOWLEDGED" | "OBJECTION_SUBMITTED" | "OBJECTION_WITHDRAWN" | "OBJECTION_UNANSWERED" | "OBJECTION_ANSWERED";
        /** @description Record a violation. */
        ViolationInput: {
            discovered_on?: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            employee_id: string;
            /** @description The investigation (the employee's statement and the findings), 1–4000 characters. */
            investigation_notes: string;
            /** @description Not after today, not before the hire date, at most a year back. */
            occurred_on: components["schemas"]["CivilDate"];
            /** @description An active type of `/v1/discipline/violation-types`. */
            violation_code: string;
        };
        ViolationPage: {
            items: components["schemas"]["Violation"][];
            page: components["schemas"]["PageInfo"];
        };
        /** @enum {string} */
        ViolationStatus: "PENDING_APPROVAL" | "APPROVED" | "REJECTED" | "CANCELLED";
        /** @description The case of one violation, oldest event first. */
        ViolationTimeline: {
            /** @description The company's answer deadline of the objection, if any. */
            answer_due_on: components["schemas"]["CivilDate"] | null;
            /** Format: uuid */
            employee_id: string;
            events: components["schemas"]["ViolationEvent"][];
            objection_deadline: components["schemas"]["CivilDate"] | null;
            statement_due_on: components["schemas"]["CivilDate"] | null;
            status: components["schemas"]["ViolationStatus"];
            /** Format: uuid */
            violation_id: string;
        };
        /** @description One violation type of the table. */
        ViolationType: {
            active: boolean;
            /** @description The section of the regulation (WORK_HOURS, WORK_ORGANISATION, BEHAVIOUR …). */
            category: string;
            code: string;
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
            /** @description Seeded from the model regulation and not yet saved by a person: verify before relying on it. */
            needs_verification: boolean;
            /** @description The penalty of the 1st, 2nd, 3rd and 4th (and every later) occurrence. */
            penalties: components["schemas"]["Penalty"][];
            updated_at: components["schemas"]["Timestamp"];
        };
        /** @description A new violation type. */
        ViolationTypeInput: {
            active: boolean;
            /** @description `^[A-Z][A-Z0-9_]{1,39}$`, e.g. WORK_HOURS. */
            category: string;
            /** @description `^[a-z][a-z0-9_]{1,59}$`, unique. */
            code: string;
            /** @description 1–300 characters. */
            name_ar: string;
            /** @description 1–300 characters. */
            name_en: string;
            /** @description Exactly 4 steps: 1st, 2nd, 3rd, 4th-and-later occurrence. */
            penalties: components["schemas"]["Penalty"][];
        };
        ViolationTypeList: {
            items: components["schemas"]["ViolationType"][];
        };
        ViolationTypeTotal: {
            /** @description Money penalties of APPROVED violations. */
            approved_deductions: components["schemas"]["Money"];
            /** Format: int64 */
            count: number;
            name_ar: string | null;
            name_en: string | null;
            violation_code: string;
        };
        /** @description The editable part of a violation type (full replacement). */
        ViolationTypeUpdate: {
            active: boolean;
            /** @description `^[A-Z][A-Z0-9_]{1,39}$`, e.g. WORK_HOURS. */
            category: string;
            /** @description 1–300 characters. */
            name_ar: string;
            /** @description 1–300 characters. */
            name_en: string;
            /** @description Exactly 4 steps: 1st, 2nd, 3rd, 4th-and-later occurrence. */
            penalties: components["schemas"]["Penalty"][];
        };
        /**
         * @description A contract wage component.
         * @enum {string}
         */
        WageComponent: "BASIC" | "HOUSING" | "OTHER";
        /** @description The employee withdraws his approved early-payment request before it is paid. */
        WithdrawLoanChangeInput: {
            /** @description Up to 300 characters. */
            reason?: string | null;
        };
        /**
         * @description The days of one employee in a run and what they moved (T-0198d).
         *     `days_paid = days_in_month − days_not_paid + days_added − days_deducted`.
         */
        WorkDays: {
            /**
             * Format: int64
             * @description What a day of absence, leave or a manual difference divides the monthly wage by. Days outside
             *     the employment (JOINED, LEFT) use `days_in_month` instead.
             */
            day_divisor: number;
            /**
             * Format: int64
             * @description Days HR added by hand (entries with `days`), as counted by the last calculation.
             */
            days_added: number;
            days_added_amount: components["schemas"]["Money"];
            /**
             * Format: int64
             * @description Days HR took off by hand.
             */
            days_deducted: number;
            days_deducted_amount: components["schemas"]["Money"];
            /**
             * Format: int64
             * @description Calendar days of the month.
             */
            days_in_month: number;
            /**
             * Format: int64
             * @description Days of `unpaid` that are not paid at all.
             */
            days_not_paid: number;
            /**
             * Format: int64
             * @description Days paid, the manual differences included. A sick day paid in part counts as paid. More than
             *     the month or below zero when the manual differences say so.
             */
            days_paid: number;
            /** @description Empty when every day of the month is paid in full. */
            unpaid: components["schemas"]["UnpaidDays"][];
        };
        /** @description A place of work of the company. */
        WorkLocation: {
            /**
             * Format: int64
             * @description Active employees who work there today.
             */
            active_employee_count: number;
            city: string | null;
            code: string | null;
            /** Format: uuid */
            id: string;
            name_ar: string;
            name_en: string;
            status: components["schemas"]["WorkLocationStatus"];
        };
        /** @description The writable fields of a work location (create and full replace). */
        WorkLocationInput: {
            /** @description 1–100 characters. */
            city?: string | null;
            /** @description 1–30 letters, digits, `_` or `-`; unique in the company. */
            code?: string | null;
            /** @description 1–200 characters. */
            name_ar: string;
            /** @description 1–200 characters. */
            name_en: string;
            /** @description ARCHIVED = nobody new can be moved there; people who are there stay. ACTIVE on creation. */
            status: components["schemas"]["WorkLocationStatus"];
        };
        /** @description Every work location, active ones first, then by Arabic name. */
        WorkLocationList: {
            items: components["schemas"]["WorkLocation"][];
        };
        /** @enum {string} */
        WorkLocationStatus: "ACTIVE" | "ARCHIVED";
        /** @description A work pattern (stored as a shift; T-0144). */
        WorkPattern: {
            active: boolean;
            /** @description The first day of this version; null = since the start. */
            applies_from: null | components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description Minutes after a period start after which a first punch is not a check-in (the period is missed unless corrected); null = no limit (patterns from before T-0144).
             */
            check_in_closes_after: number | null;
            /**
             * Format: int32
             * @description Minutes before a period start from which a check-in belongs to it.
             */
            check_in_opens_before: number;
            /**
             * Format: int32
             * @description Minutes after the last period end until which a check-out belongs to the day.
             */
            check_out_closes_after: number;
            /** @description Generated by the server. */
            code: string;
            /**
             * Format: int32
             * @description Colour token 1–8 (`shift-1` … `shift-8`).
             */
            color: number;
            /**
             * Format: int32
             * @description Total work above it is flagged (R-WH-09).
             */
            daily_cap_minutes: number;
            /** Format: int32 */
            early_leave_grace_minutes: number;
            has_ramadan_times: boolean;
            /** Format: uuid */
            id: string;
            is_default: boolean;
            kind: components["schemas"]["PatternKind"];
            late_counts_from: components["schemas"]["LateCountsFrom"];
            /** Format: int32 */
            late_grace_minutes: number;
            missing_out_rule: components["schemas"]["MissingOutRule"];
            name_ar: string;
            name_en: string;
            /** @description Internal note. */
            note: string | null;
            /** @description OPEN only, `HH:MM`; the day's punches count from this time (default 00:00). */
            open_earliest: string | null;
            /** @description OPEN only, `HH:MM`. */
            open_latest: string | null;
            open_mode: null | components["schemas"]["OpenMode"];
            /**
             * Format: int32
             * @description OPEN only; per working day (DAILY) or per week (WEEKLY).
             */
            open_required_minutes: number | null;
            /** Format: int32 */
            ot_min_minutes: number;
            ot_mode: components["schemas"]["OvertimeMode"];
            /** @description Overtime without an approved assignment is counted as unapproved (never paid automatically). */
            ot_needs_assignment: boolean;
            /**
             * Format: int64
             * @description Employees whose published schedule today is this pattern.
             */
            people_count: number;
            /** @description FIXED only (OPEN = empty). */
            periods: components["schemas"]["PatternPeriod"][];
            ramadan_periods: components["schemas"]["PatternPeriod"][];
            warnings: components["schemas"]["PatternWarning"][];
            /** @description ISO weekdays with work, ascending. */
            work_days: number[];
        };
        /** @description A pattern, whole (create, and replace from `apply_from`). Omitted settings take the defaults. */
        WorkPatternInput: {
            /** @description Update only; at least tomorrow (default tomorrow). */
            apply_from?: null | components["schemas"]["CivilDate"];
            /**
             * Format: int32
             * @description 0–720, default 240.
             */
            check_in_closes_after?: number | null;
            /**
             * Format: int32
             * @description 0–720, default 60.
             */
            check_in_opens_before?: number | null;
            /**
             * Format: int32
             * @description 0–720, default 240.
             */
            check_out_closes_after?: number | null;
            /**
             * Format: int32
             * @description 1–8; default the next unused.
             */
            color?: number | null;
            /**
             * Format: int32
             * @description 60–600, default 600 (editable down only).
             */
            daily_cap_minutes?: number | null;
            /**
             * Format: int32
             * @description 0–240, default 0.
             */
            early_leave_grace_minutes?: number | null;
            /** @description Make it the company default from `apply_from` (create - from tomorrow). */
            is_default?: boolean | null;
            kind: components["schemas"]["PatternKind"];
            late_counts_from?: null | components["schemas"]["LateCountsFrom"];
            /**
             * Format: int32
             * @description 0–240, default 15.
             */
            late_grace_minutes?: number | null;
            missing_out_rule?: null | components["schemas"]["MissingOutRule"];
            name_ar: string;
            name_en: string;
            /** @description 0–300 characters. */
            note?: string | null;
            open_earliest?: string | null;
            open_latest?: string | null;
            open_mode?: null | components["schemas"]["OpenMode"];
            /**
             * Format: int32
             * @description OPEN, required. DAILY 60–720, WEEKLY 60–3600.
             */
            open_required_minutes?: number | null;
            /**
             * Format: int32
             * @description 0–240, default 30.
             */
            ot_min_minutes?: number | null;
            ot_mode?: null | components["schemas"]["OvertimeMode"];
            /** @description Default true (R-OT-06). */
            ot_needs_assignment?: boolean | null;
            /** @description FIXED, required; up to 3 per weekday, not overlapping. */
            periods?: components["schemas"]["PatternPeriodInput"][] | null;
            /** @description FIXED with Ramadan times; omit or empty = none. */
            ramadan_periods?: components["schemas"]["PatternPeriodInput"][] | null;
            /** @description OPEN only (FIXED derives them from `periods`). ISO weekdays. */
            work_days?: number[] | null;
        };
        WorkPatternList: {
            items: components["schemas"]["WorkPattern"][];
        };
        /** @description The generated file (personal data: IBANs + identity numbers). */
        WpsFile: {
            /** @description The file text (CRLF line ends). */
            content: string;
            /** @description `text/csv`. */
            content_type: string;
            /** @description e.g. `WPS_<establishment>_2026-11.csv`. */
            file_name: string;
            /**
             * Format: int32
             * @description EDR records in the file.
             */
            record_count: number;
            /** @description Employees left out of the file. */
            skipped: components["schemas"]["WpsSkipped"][];
            /** @description Sum of the EDR amounts (halalas). */
            total_amount: components["schemas"]["Money"];
        };
        WpsSkipped: {
            employee_code: string;
            /** Format: uuid */
            employee_id: string;
            reason: components["schemas"]["SkipReason"];
        };
        /**
         * Format: binary
         * @description An Excel workbook (.xlsx): Arabic headers, right-to-left sheets, number and date cells.
         */
        XlsxWorkbook: string;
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
    listPermissionHolders: {
        parameters: {
            query?: {
                /** @description Keep only users whose effective reach covers this employee. */
                employee_id?: string;
            };
            header?: never;
            path: {
                code: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The holders. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PermissionHolderList"];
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
    exportPermissionHolders: {
        parameters: {
            query?: {
                /** @description Keep only users whose effective reach covers this employee. */
                employee_id?: string;
            };
            header?: never;
            path: {
                code: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The CSV file. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HoldersExport"];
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
    createRole: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RoleCreateInput"];
            };
        };
        responses: {
            /** @description The new role. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RoleView"];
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
    getRole: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                role_code: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The role. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RoleView"];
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
    deleteRole: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                role_code: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The role was deleted. */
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
    updateRole: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                role_code: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RoleUpdateInput"];
            };
        };
        responses: {
            /** @description The changed role. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RoleView"];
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
    replaceRoleGrants: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                role_code: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RoleGrantsInput"];
            };
        };
        responses: {
            /** @description The role after the change and the difference. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RoleGrantsChange"];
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
    restoreRoleDefaults: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                role_code: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RestoreDefaultsInput"];
            };
        };
        responses: {
            /** @description The role after the change and the difference. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RoleGrantsChange"];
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
    getEffectivePermissions: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                membership_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The user's effective permissions, sorted by code. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EffectivePermissionList"];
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
    changeRoleScope: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                membership_id: string;
                role_code: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AssignmentScopeInput"];
            };
        };
        responses: {
            /** @description The changed role assignment. */
            200: {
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
    previewRoleAssignment: {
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
            /** @description Employees reached per permission of the role. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AssignmentPreview"];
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
    getAlertSettings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The alert settings (defaults filled in). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AlertSettings"];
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
    updateAlertSettings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AlertSettings"];
            };
        };
        responses: {
            /** @description The alert settings after the change. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AlertSettings"];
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
    listAllRequests: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Sent on or after this day (`YYYY-MM-DD`, Saudi time). */
                from?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Only requests whose approver is past the time limit. */
                overdue?: boolean;
                /** @description Part of the name or the employee code of the person the request is about (at most 100 characters). */
                q?: string;
                request_type_code?: string;
                status?: "IN_APPROVAL" | "APPROVED" | "REJECTED" | "RETURNED" | "CANCELLED";
                /** @description Sent on or before this day (`YYYY-MM-DD`, Saudi time). */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every request about a person in your reach, newest first, with whom it waits for and since when. Needs `approvals.request.read`; `total` counts only what you may see. 400 `q` TOO_LONG, `from` AFTER_TO. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestOverviewPage"];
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
    exportAllRequests: {
        parameters: {
            query?: {
                /** @description Sent on or after this day (`YYYY-MM-DD`, Saudi time). */
                from?: string;
                /** @description Only requests whose approver is past the time limit. */
                overdue?: boolean;
                /** @description Part of the name or the employee code of the person the request is about (at most 100 characters). */
                q?: string;
                request_type_code?: string;
                status?: "IN_APPROVAL" | "APPROVED" | "REJECTED" | "RETURNED" | "CANCELLED";
                /** @description Sent on or before this day (`YYYY-MM-DD`, Saudi time). */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The same requests as an Excel workbook (attachment, not cached): no amounts, answers or comments. 400 `from` TOO_MANY_ROWS above 5000 requests. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    updateApprovalChain: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                chain_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ChainInput"];
            };
        };
        responses: {
            /** @description The updated chain (version + 1). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Chain"];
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
    listDelegations: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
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
            /** @description Delegations from or to you, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DelegationPage"];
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
    createDelegation: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DelegationInput"];
            };
        };
        responses: {
            /** @description The created delegation. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Delegation"];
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
    revokeDelegation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                delegation_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The revoked delegation. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Delegation"];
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
    listApprovalHistory: {
        parameters: {
            query?: {
                /** @description Whose decisions; omit for your own. Anyone else needs `approvals.request.read`. */
                actor_membership_id?: string;
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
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
            /** @description History rows written by one actor, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistoryPage"];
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
    listApprovalInbox: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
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
            /** @description Requests waiting for your decision, oldest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestPage"];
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
    listRequestTypes: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every request type of the company. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestTypePage"];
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
    createRequestType: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RequestTypeInput"];
            };
        };
        responses: {
            /** @description The created request type. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestType"];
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
    getRequestType: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One request type with its designer state. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestType"];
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
    updateRequestType: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RequestTypeUpdate"];
            };
        };
        responses: {
            /** @description The updated request type. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestType"];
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
    deleteRequestType: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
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
    updateRequestAfterApproval: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AfterApproval"];
            };
        };
        responses: {
            /** @description The request type with its new notify targets. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestType"];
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
    updateRequestAudience: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["Audience"];
            };
        };
        responses: {
            /** @description The request type with its new audience (applies at once). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestType"];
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
    previewRequestAudience: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["Audience"];
            };
        };
        responses: {
            /** @description How many employees the audience matches now, and up to 20 of their ids. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AudiencePreview"];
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
    listApprovalChains: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The chains of the request type, highest priority first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ChainPage"];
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
    createApprovalChain: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ChainInput"];
            };
        };
        responses: {
            /** @description The created chain. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Chain"];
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
    getRequestForm: {
        parameters: {
            query?: {
                /** @description `draft` (default: the draft, else the published version), `published`, or a version number. */
                version?: string;
            };
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The form fields of that version. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestForm"];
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
    updateRequestForm: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RequestFormInput"];
            };
        };
        responses: {
            /** @description The saved draft (errors name `fields[i].…`; removing a field a chain condition uses → 409). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestForm"];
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
    discardRequestFormDraft: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The unpublished draft is discarded; the published version stays. */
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
    publishRequestType: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PublishInput"];
            };
        };
        responses: {
            /** @description The published type (new form version). Audited `approvals.type.publish`. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestType"];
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
    checkRequestTypePublish: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_type_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Blocking errors, warnings and the changes since the published version. Writes nothing. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PublishCheck"];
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
    listAvailableRequestTypes: {
        parameters: {
            query?: {
                /** @description On behalf of this employee (needs `approvals.request.submit_on_behalf` covering him); omit for yourself. */
                subject_employee_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The published, enabled types the caller (or the subject) may submit now, with their published form. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AvailableTypePage"];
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
    listMyRequests: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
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
            /** @description Your own requests, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestPage"];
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
    submitRequest: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SubmitInput"];
            };
        };
        responses: {
            /** @description The submitted request, waiting at step 1. Company-defined types only: 400 `request_type_code` STARTS_IN_MODULE for a built-in type (one with a `module`), which starts from its own module. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApprovalRequest"];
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
    getRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The request with its steps and full history. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestDetail"];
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
    cancelRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CancelInput"];
            };
        };
        responses: {
            /** @description The cancelled request. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApprovalRequest"];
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
    decideRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DecisionInput"];
            };
        };
        responses: {
            /** @description The request after the decision. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApprovalRequest"];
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
    downloadRequestPdf: {
        parameters: {
            query?: {
                /** @description The PDF language (default `AR`). */
                language?: "AR" | "EN";
            };
            header?: never;
            path: {
                request_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One request with its details and decisions as an A4 PDF (Arabic or English; attachment, not cached), for whoever may open it and with what he sees there. 400 `request_id` TOO_LONG when the file would be too large. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    remindRequestApprover: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Whoever the request waits for was told again (APPROVAL_REMINDER). Needs `approvals.request.read`; 404 for an unknown request and for one out of your reach. At most once a day (Saudi time) for a request, whoever presses, the automatic reminder included: 409 `reminder` ALREADY_SENT_TODAY. 409 `status` NOT_WAITING; `assignee` NOBODY_TO_REMIND (nobody, or only you). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RequestReminder"];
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
    resubmitRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ResubmitInput"];
            };
        };
        responses: {
            /** @description The request in its new round, waiting at step 1. 409 `request_type_code` SENT_FROM_RECORD for a `payroll_run`: correct the run and send it for approval again (a new request). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApprovalRequest"];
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
    dryRunRequest: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DryRunInput"];
            };
        };
        responses: {
            /** @description Eligibility, limit and the path the request would take now. Writes nothing. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DryRun"];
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
    listCustodyAssets: {
        parameters: {
            query?: {
                category?: "LAPTOP" | "PHONE" | "VEHICLE" | "ACCESS_CARD" | "SIM_CARD" | "KEY" | "TOOL" | "UNIFORM" | "OTHER";
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Part of the asset code, the number or the name (at most 100 characters). */
                q?: string;
                /** @description Finer than `status`: tells maintenance, lost and written off apart. */
                state?: "AVAILABLE" | "ASSIGNED" | "MAINTENANCE" | "LOST" | "RETIRED";
                status?: "AVAILABLE" | "ASSIGNED" | "RETIRED";
                type_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The asset catalog by asset code, with the current holder. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AssetPage"];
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
    createCustodyAsset: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AssetInput"];
            };
        };
        responses: {
            /** @description The new AVAILABLE asset. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Asset"];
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
    getCustodyAsset: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                asset_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The asset with its current holder. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Asset"];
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
    updateCustodyAsset: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                asset_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AssetUpdate"];
            };
        };
        responses: {
            /** @description The updated asset (not RETIRED). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Asset"];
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
    setCustodyAssetMaintenance: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                asset_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyMaintenanceInput"];
            };
        };
        responses: {
            /** @description The asset in maintenance, or back in stock (repaired, or a lost one that was found). Needs `custody.asset.manage`; 409 `state` NOT_AVAILABLE / NOT_IN_MAINTENANCE. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Asset"];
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
    retireCustodyAsset: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                asset_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The RETIRED asset (it must not be with an employee). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Asset"];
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
    listCustodyAssignments: {
        parameters: {
            query?: {
                /** @description The history of one asset. */
                asset_id?: string;
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description One employee's custody (needs read on him); omit for the whole company (scope ALL). */
                employee_id?: string;
                /** @description OPEN and expected back on or before this day (`YYYY-MM-DD`). */
                expected_before?: string;
                /** @description Employees of one legal entity. */
                legal_entity_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                stage?: "AWAITING_RECEIPT" | "DISPUTED" | "HELD" | "RETURN_DUE" | "RETURNED" | "CANCELLED";
                status?: "OPEN" | "RETURNED" | "CANCELLED";
                type_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Custody assignments, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AssignmentPage"];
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
    assignCustody: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AssignmentInput"];
            };
        };
        responses: {
            /** @description The OPEN assignment; the asset is now ASSIGNED. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Assignment"];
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
    getCustodyAssignment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The assignment. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Assignment"];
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
    acknowledgeCustody: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody?: {
            content: {
                "application/json": components["schemas"]["AcknowledgeInput"] | null;
            };
        };
        responses: {
            /** @description Receipt acknowledged: by the employee himself (EMPLOYEE) or, by HR, the signed paper form (SIGNED_FORM). The body names the undertaking he accepted; it must be the one in force (409 `undertaking_id` STALE) and may be left out unless `undertaking_required` (400 REQUIRED). 409 `status` DISPUTED. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Assignment"];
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
    cancelCustodyHandover: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description HR cancels a disputed hand-over that did not take place: the asset is AVAILABLE again and the request it answered waits again. 409 `status` NOT_DISPUTED. Never one's own item (400 OWN_CUSTODY). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Assignment"];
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
    correctCustodyHandover: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyCorrectionInput"];
            };
        };
        responses: {
            /** @description HR corrects the condition and the accessories of a disputed hand-over; the employee is asked to confirm again. 409 `status` NOT_DISPUTED. Never one's own item (400 OWN_CUSTODY). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Assignment"];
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
    disputeCustody: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyDisputeInput"];
            };
        };
        responses: {
            /** @description The employee himself reports a problem with a hand-over instead of confirming it; the custody officers are told (CUSTODY_DISPUTED). 409 `acknowledged` ALREADY_ACKNOWLEDGED, `status` DISPUTED / NOT_OPEN. Audited without the note. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Assignment"];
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
    setCustodyExpectedReturn: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyExpectedReturnInput"];
            };
        };
        responses: {
            /** @description HR moves or removes the expected return of an OPEN assignment; the employee is told about a new day (CUSTODY_RETURN_DUE). Never one's own item (400 OWN_CUSTODY). Audited with the day before. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Assignment"];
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
    downloadCustodyReceiptPdf: {
        parameters: {
            query?: {
                /** @description Which receipt (default `HANDOVER`). */
                kind?: "HANDOVER" | "RETURN";
                /** @description The PDF language (default `AR`). */
                language?: "AR" | "EN";
            };
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The hand-over or return receipt as a PDF, rendered on demand, never stored; notes are not printed. 409 `status` DISPUTED / CANCELLED (hand-over), NOT_RETURNED / LOST (return). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    returnCustody: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ReturnInput"];
            };
        };
        responses: {
            /** @description The RETURNED assignment; the asset is AVAILABLE again, in maintenance when it came back DAMAGED, and lost when LOST. Never one's own item (400 OWN_CUSTODY). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Assignment"];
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
    transferCustody: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyTransferInput"];
            };
        };
        responses: {
            /** @description Moves an item to another employee in one step: the first assignment is RETURNED and a new one waits for the new employee's confirmation. Needs `custody.assignment.manage` on both. 400 `condition` RETURN_INSTEAD for DAMAGED / LOST. Never one's own item (400 OWN_CUSTODY). Both audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyTransfer"];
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
    getCustodyClearance: {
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
            /** @description The employee's outstanding (not returned) custody; cleared = nothing outstanding. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Clearance"];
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
    downloadCustodyClearancePdf: {
        parameters: {
            query?: {
                /** @description The PDF language (default `AR`). */
                language?: "AR" | "EN";
            };
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The printed clearance of an employee who holds nothing any more. 409 `outstanding` CUSTODY_OUTSTANDING while an item is still with him. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    listCustodyRequests: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description One employee's requests (needs read on him); omit for the whole company (scope ALL). */
                employee_id?: string;
                kind?: "ISSUE" | "RETURN";
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                status?: "PENDING" | "APPROVED" | "REJECTED" | "CANCELLED" | "COMPLETED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Custody requests in every status, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyRequestPage"];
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
    createCustodyRequest: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyRequestInput"];
            };
        };
        responses: {
            /** @description The caller's own request. ISSUE: an item of a type, PENDING in the approvals engine (type `custody_request`). RETURN: to give back an item he holds, waits for the collection at once. Needs `custody.request.submit`. 409 `assignment_id` ALREADY_REQUESTED. Audited without the reason. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyRequest"];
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
    getCustodyRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The custody request. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyRequest"];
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
    cancelCustodyRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                request_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Withdraws a request that waits for the hand-over or the collection: by the employee himself or with `custody.assignment.manage` on him. 409 `status` NOT_WAITING: a PENDING one is cancelled through its approval request. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyRequest"];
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
    getCustodySummary: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description What waits in the company's custody today. Needs `custody.assignment.read` company-wide. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodySummary"];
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
    listCustodyTypes: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every type of custody item, archived ones last; the 9 built-in ones are written on first use. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyTypeList"];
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
    createCustodyType: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyTypeInput"];
            };
        };
        responses: {
            /** @description The new type. Needs `custody.asset.manage`; 409 `name_ar` DUPLICATE. Audited. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyType"];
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
    updateCustodyType: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                type_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyTypeUpdate"];
            };
        };
        responses: {
            /** @description The updated type (`active: false` archives it; its items keep it). Needs `custody.asset.manage`; 409 `name_ar` DUPLICATE. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyType"];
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
    getCustodyUndertaking: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The custody undertaking in force: what the employee reads before he confirms a receipt. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyUndertaking"];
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
    updateCustodyUndertaking: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CustodyUndertakingInput"];
            };
        };
        responses: {
            /** @description A new version of the undertaking; earlier confirmations keep the wording they accepted. Needs `custody.asset.manage`. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CustodyUndertaking"];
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
    listObjections: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description One employee's objections (needs read on him); omit for the whole company (scope ALL). */
                employee_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description `true`: only open objections whose answer deadline has passed. */
                overdue?: boolean;
                status?: "SUBMITTED" | "ACCEPTED" | "AMENDED" | "REJECTED" | "WITHDRAWN";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Objections (grievances, Labour Law Art. 72), newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ObjectionPage"];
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
    getObjection: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                objection_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The objection with its deadlines, decision and refund. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Objection"];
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
    decideObjection: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                objection_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ObjectionDecisionInput"];
            };
        };
        responses: {
            /** @description The decided objection. ACCEPTED voids the penalty, AMENDED reduces it (never increases it), REJECTED keeps it; money already deducted above the new amount is refunded by the next payroll run. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Objection"];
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
    listViolationTypes: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The violation table (penalty per occurrence), seeded from the model work regulation on first use. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViolationTypeList"];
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
    createViolationType: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ViolationTypeInput"];
            };
        };
        responses: {
            /** @description The new violation type. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViolationType"];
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
    updateViolationType: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_code: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ViolationTypeUpdate"];
            };
        };
        responses: {
            /** @description The updated violation type (recorded violations keep their penalty). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViolationType"];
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
    listViolations: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description One employee's violations (needs read on him); omit for the whole company (scope ALL). */
                employee_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                status?: "PENDING_APPROVAL" | "APPROVED" | "REJECTED" | "CANCELLED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Recorded violations, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViolationPage"];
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
    recordViolation: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ViolationInput"];
            };
        };
        responses: {
            /** @description The violation with its frozen penalty, PENDING_APPROVAL; the approvals request is created in the same transaction. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Violation"];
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
    getViolation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The violation with its penalty and deduction status. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Violation"];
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
    getViolationTimeline: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The ordered events of the case (recorded, charge notified, statement, decided, decision notified, acknowledged, objection, answer) with the computed deadlines. Never the investigation notes (T-0142). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViolationTimeline"];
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
    previewPenalty: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PenaltyPreviewInput"];
            };
        };
        responses: {
            /** @description The penalty the table proposes (occurrence in the 180-day look-back, money); nothing is recorded. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PenaltyProposal"];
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
    listEosRules: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every rules version (Art. 84/85/111 as data), oldest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EosRulesList"];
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
    createEosRulesVersion: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EosRulesInput"];
            };
        };
        responses: {
            /** @description The new rules version. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EosRulesVersion"];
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
    listEosSettlements: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                employee_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                status?: "DRAFT" | "PENDING_APPROVAL" | "CONFIRMED" | "CANCELLED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Settlements, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SettlementPage"];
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
    createEosSettlement: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SettlementInput"];
            };
        };
        responses: {
            /** @description The calculated DRAFT settlement. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settlement"];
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
    getEosSettlement: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                settlement_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The settlement. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settlement"];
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
    cancelEosSettlement: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                settlement_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The settlement, CANCELLED (drafts only). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settlement"];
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
    resolveEosSettlementCustody: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                settlement_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SettlementCustodyInput"];
            };
        };
        responses: {
            /** @description The DRAFT recalculated with the new custody resolution: the charged items are deducted (CUSTODY_CHARGE line); uncharged items need the override reason before the settlement can be sent (409 CUSTODY_OUTSTANDING on submit). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settlement"];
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
    getEosSettlementDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                settlement_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The data of the printable settlement (PDF rendered by the client). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SettlementDocument"];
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
    recalculateEosSettlement: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                settlement_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RecalculateInput"];
            };
        };
        responses: {
            /** @description The DRAFT recalculated with today's data (and new terms when given). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settlement"];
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
    submitEosSettlement: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                settlement_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The settlement, recalculated and PENDING_APPROVAL (a person confirms it in the approvals inbox). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settlement"];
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
    listFiles: {
        parameters: {
            query: {
                /** @description Id of the record. */
                owner_id: string;
                /** @description Code of the kind of record. */
                owner_type: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The files of the record. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FileList"];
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
    registerFile: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewFileInput"];
            };
        };
        responses: {
            /** @description AWAITING_UPLOAD; send the bytes with uploadFileContent. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FileRecord"];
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
    getFile: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                file_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The file's details, never its content. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FileRecord"];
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
    removeFile: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                file_id: string;
            };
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
    checkFileAgain: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                file_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The file, QUARANTINED until it is checked. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FileRecord"];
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
    uploadFileContent: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                file_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/octet-stream": components["schemas"]["FileContent"];
            };
        };
        responses: {
            /** @description Received and QUARANTINED until it is checked. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FileRecord"];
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
    createFileLink: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                file_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The link. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FileLink"];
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
    openFileLink: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The last part of the link's `url`. */
                token: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The bytes of the file. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/octet-stream": components["schemas"]["FileContent"];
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
    countLeaveDays: {
        parameters: {
            query: {
                end_date: string;
                leave_type_code: string;
                start_date: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description How many days a leave of the type counts between the dates. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DayCountResult"];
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
    adjustLeaveBalance: {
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
                "application/json": components["schemas"]["BalanceAdjustmentInput"];
            };
        };
        responses: {
            /** @description The balance after the adjustment. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveBalance"];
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
    listLeaveBalances: {
        parameters: {
            query?: {
                /** @description The day the balance is computed for (`YYYY-MM-DD`); default today (Saudi time). */
                as_of?: string;
            };
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The employee's balances (annual and sick), hundredths of a day. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BalanceList"];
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
    listHolidays: {
        parameters: {
            query: {
                /** @description Gregorian year, 2000–2100. */
                year: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The public holidays of one year, by date. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HolidayList"];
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
    createHoliday: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["HolidayInput"];
            };
        };
        responses: {
            /** @description The created holiday. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Holiday"];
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
    deleteHoliday: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                holiday_id: string;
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
    getMyLeave: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Your own employee record, if your user is linked to one. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MyLeave"];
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
    listLeaveRequests: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /**
                 * @description One employee (scope-checked). Omit: the whole company with a company-wide `leave.request.read`,
                 *     otherwise your own requests.
                 */
                employee_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                status?: "PENDING" | "APPROVED" | "REJECTED" | "CANCELLED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of leave requests, newest start date first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveRequestPage"];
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
    submitLeaveRequest: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LeaveRequestInput"];
            };
        };
        responses: {
            /** @description The leave request, PENDING in its approval chain. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveRequest"];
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
    getLeaveRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                leave_request_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The leave request. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveRequest"];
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
    previewLeaveCancellation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                leave_request_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description What taking this approved leave back would do: the days, the balance before and after, and the pay runs it touches. Nothing is changed. Needs `leave.type.manage` on the employee; 400 `leave_request_id: OWN_LEAVE` for one's own leave; 409 `status: NOT_APPROVED` unless it is approved. A locked pay run is no error here but `refusal`. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveCancellationPreview"];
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
    cancelApprovedLeave: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                leave_request_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CancelLeaveInput"];
            };
        };
        responses: {
            /** @description HR took the approved leave back: CANCELLED with `cancellation`, the days are back in the balance and attendance no longer counts them as leave, the open tasks a rule made for it are cancelled, and the employee is told (LEAVE_CANCELLED). Pressed again: the same answer, nothing happens twice. Needs `leave.type.manage` on the employee; 400 `leave_request_id: OWN_LEAVE`, `reason: LENGTH`; 409 `status: NOT_APPROVED`, `pay_run: PAYROLL_LOCKED` (a day is in a locked pay run: correct it with an entry in the next run), `month: PAYROLL_BUSY` (try again), `balance: DAYS_NOT_COUNTED` (imported leave that is not in the used days). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveRequest"];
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
    listLeaveTypes: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every leave type, in the version in force today. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveTypeList"];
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
    createLeaveTypeVersion: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                leave_type_code: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LeaveTypeVersionInput"];
            };
        };
        responses: {
            /** @description The new version (a law or policy change from its effective date). */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveType"];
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
    listLetters: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description One employee's letters (needs read on him); omit for the whole company (scope ALL). */
                employee_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                status?: "PENDING" | "ISSUED" | "REJECTED" | "CANCELLED" | "REVOKED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description HR letters, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LetterPage"];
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
    requestLetter: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LetterInput"];
            };
        };
        responses: {
            /** @description The PENDING letter; the approvals request is created in the same transaction. The PDF is generated when it is approved. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Letter"];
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
    getLetter: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                letter_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The letter and its status. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Letter"];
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
    downloadLetterPdf: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                letter_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The PDF of an ISSUED letter (attachment, not cached). 409 NOT_ISSUED / REVOKED otherwise. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    revokeLetter: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                letter_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The REVOKED letter: the public check answers not valid from now on. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Letter"];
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
    listLetterTemplates: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every letter template of the company (Arabic + English per type; built-in wording seeded on first use) and the placeholder list. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LetterTemplateList"];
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
    updateLetterTemplate: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                language: "AR" | "EN";
                letter_type: "SALARY_CERTIFICATE" | "EXPERIENCE" | "NOC" | "EMBASSY" | "SALARY_TRANSFER";
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LetterTemplateInput"];
            };
        };
        responses: {
            /** @description The template with its new wording (plain text with placeholders; an unknown placeholder is refused). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LetterTemplate"];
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
    verifyLetter: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The code printed on the letter (`XXXX-XXXX-XXXX-XXXX`; case, dashes and spaces ignored). */
                code: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Public check of a printed letter, no sign-in: valid or not, and for an issued or revoked letter its type and issue date. Nothing else. Rate limited per source (429). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LetterVerification"];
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
    listLoans: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description One employee's loans (needs read on him); omit for the whole company (scope ALL). */
                employee_id?: string;
                /** @description `YYYY-MM`: loans whose first installment falls in this month. */
                first_month?: string;
                kind?: "LOAN" | "ADVANCE";
                /** @description Loans of employees of this legal entity. */
                legal_entity_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Loans of employees of this organisation unit. */
                org_unit_id?: string;
                stage?: "AWAITING_APPROVAL" | "AWAITING_PAYOUT" | "REPAYING" | "REPAID" | "REJECTED" | "CANCELLED";
                status?: "PENDING" | "ACTIVE" | "COMPLETED" | "REJECTED" | "CANCELLED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Loans and advances with their schedule and balance, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoanPage"];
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
    requestLoan: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LoanInput"];
            };
        };
        responses: {
            /** @description The PENDING loan with its planned schedule; the approvals request is created in the same transaction. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Loan"];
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
    getLoan: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The loan with its schedule, repaid and outstanding amounts. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Loan"];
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
    cancelLoan: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CancelLoanInput"];
            };
        };
        responses: {
            /** @description Cancels an approved loan that was NOT paid out yet (stage AWAITING_PAYOUT); its installments become CANCELLED. Needs `loans.loan.manage`; never one's own loan. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Loan"];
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
    listLoanChangeRequests: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every change request of the loan, newest first. Needs `loans.loan.read` on the employee. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoanChangeRequestList"];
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
    requestLoanChange: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LoanChangeInput"];
            };
        };
        responses: {
            /** @description The employee asks to postpone, reschedule or settle his OWN repaying loan (`loans.loan.request`); approvals type `loan_change`. An approved POSTPONE / RESCHEDULE is applied by the system; an approved SETTLE waits for HR to record the payment. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoanChangeRequest"];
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
    closeLoanChangeRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
                request_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CloseLoanChangeInput"];
            };
        };
        responses: {
            /** @description HR closes an approved early-payment request nobody paid (NOT_APPLIED, `outcome_code` NOT_PAID). Needs `loans.loan.manage` on the employee; never on one's own loan. 409 NOT_OPEN unless it is an approved SETTLE request. Audited, notice LOAN_CHANGE_DECIDED. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoanChangeRequest"];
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
    withdrawLoanChangeRequest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
                request_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["WithdrawLoanChangeInput"];
            };
        };
        responses: {
            /** @description The employee withdraws his OWN approved early-payment request before it is paid (NOT_APPLIED, `outcome_code` WITHDRAWN). Needs `loans.loan.request`. 409 NOT_OPEN unless it is an approved SETTLE request; a pending one is withdrawn through its approval. Audited; nobody is notified. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoanChangeRequest"];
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
    disburseLoan: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DisburseInput"];
            };
        };
        responses: {
            /** @description Records that the approved loan was paid to the employee OUTSIDE the system (no money moves). Needs `loans.loan.disburse` on the employee; never on one's own loan. Once only (409 ALREADY_DISBURSED). Installments whose month passed shift by whole months; payroll deducts only paid-out loans. Audited, event `loan.disbursed`, notice LOAN_DISBURSED. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Loan"];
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
    correctLoanDisbursement: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CorrectDisbursementInput"];
            };
        };
        responses: {
            /** @description Corrects the date, method or reference of a recorded payout, with a reason. Needs `loans.loan.disburse` on the employee; never on one's own loan. The first entry stays in `disbursement.first_entry`; neither the amount nor the schedule changes. 409 NOT_DISBURSED / STALE; 400 as for the payout, or NOTHING_CHANGED. Audited; the employee is not notified. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Loan"];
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
    postponeLoanInstallments: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PostponeInput"];
            };
        };
        responses: {
            /** @description Moves free SCHEDULED installments to the months after the last one (balance unchanged). Needs `loans.loan.manage`; never one's own loan. 409 IN_PAYROLL / POSTPONE_LIMIT / AFTER_EXIT / STALE. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Loan"];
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
    rescheduleLoan: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RescheduleInput"];
            };
        };
        responses: {
            /** @description Cancels the free installments (RESCHEDULED) and appends a new schedule version for the same free balance; principal and repaid unchanged. Needs `loans.loan.manage`; never one's own loan. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Loan"];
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
    previewLoanReschedule: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ReschedulePlanInput"];
            };
        };
        responses: {
            /** @description The free installments before and the new plan after, with the policy checks. Nothing is written. Needs `loans.loan.read` on the employee. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReschedulePreview"];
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
    settleLoanEarly: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody?: {
            content: {
                "application/json": components["schemas"]["SettleInput"] | null;
            };
        };
        responses: {
            /** @description Early settlement (needs `loans.loan.manage`, never one's own loan, only a paid-out loan): without a body the installments no payroll run holds are settled as before; with a body the payment (date, method, reference) is recorded and a partial amount settles the last installments first or lowers the remaining ones. While an approved SETTLE request of the loan waits for its payment, only a payment with its `change_request_id` is taken (409 `change_request_id` APPROVED_REQUEST_OPEN). The loan is COMPLETED (EARLY_SETTLEMENT) when nothing is left. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EarlySettlement"];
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
    downloadLoanStatementPdf: {
        parameters: {
            query?: {
                /** @description The PDF language (default `AR`). */
                language?: "AR" | "EN";
            };
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The loan statement (titled as a repayment certificate once the loan is repaid) as a PDF, rendered on demand, never stored. Needs `loans.loan.read` on the employee; only after approval. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    getLoanTimeline: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                loan_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description What happened to the loan, oldest first. Needs `loans.loan.read` on the employee. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoanTimeline"];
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
    previewLoan: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LoanInput"];
            };
        };
        responses: {
            /** @description Eligibility lines (company loan policy, T-0154) and the schedule the request would get, with the employee's other open loans. Nothing is written. Same permissions as a request. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoanPreview"];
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
    getLoanSummary: {
        parameters: {
            query?: {
                /** @description One employee's loans (needs read on him); omit for the whole company (scope ALL). */
                employee_id?: string;
                /** @description `YYYY-MM`: loans whose first installment falls in this month. */
                first_month?: string;
                kind?: "LOAN" | "ADVANCE";
                /** @description Loans of employees of this legal entity. */
                legal_entity_id?: string;
                /** @description Loans of employees of this organisation unit. */
                org_unit_id?: string;
                stage?: "AWAITING_APPROVAL" | "AWAITING_PAYOUT" | "REPAYING" | "REPAID" | "REJECTED" | "CANCELLED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Totals over EVERY loan matching the filters (not one page), same permission as the list. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoanSummary"];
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
    getMyAttendanceMonth: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The caller's month. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MyAttendanceMonth"];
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
    listMyNotifications: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Only notifications you have not read yet (default false). */
                unread_only?: boolean;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of your notifications, unread first, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["NotificationPage"];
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
    markMyNotificationRead: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                notification_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Marked as read. */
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
    markAllMyNotificationsRead: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description All your notifications are read. */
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
    getMyUnreadNotificationCount: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Your unread count. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["NotificationUnreadCount"];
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
    listMyPayslips: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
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
            /** @description The caller's payslips of LOCKED payroll runs, newest month first (empty when not linked to an employee). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MyPayslipPage"];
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
    getMyPayslip: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The caller's payslip of a LOCKED run. 404 when the run is unknown, not locked, or has no payslip of the caller. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Payslip"];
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
    downloadMyPayslipPdf: {
        parameters: {
            query?: {
                /** @description The PDF language (default `AR`). */
                language?: "AR" | "EN";
            };
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The caller's payslip of a LOCKED run as a PDF (Arabic or English; attachment, not cached). 404 as for the JSON payslip. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    getMySchedule: {
        parameters: {
            query: {
                from: string;
                /** @description Inclusive; at most 62 days after `from`. */
                to: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One day per date. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MySchedule"];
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
    getMySummary: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The caller's employee home in one call. A section is null when the caller may not read it (or is not linked to an employee). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MySummary"];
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
    listMyViolations: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                status?: "PENDING_APPROVAL" | "APPROVED" | "REJECTED" | "CANCELLED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The caller's own violations, newest first, pending ones included (read-only; empty when not linked to an employee). The employee view: no investigation notes or other HR-internal fields. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MyViolationPage"];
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
    getMyViolation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One of the caller's own violations (the employee view); 404 for anyone else's. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MyViolation"];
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
    acknowledgeMyViolation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The caller confirmed he read the decision (APPROVED only; repeating it changes nothing). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MyViolation"];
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
    fileMyObjection: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ObjectionInput"];
            };
        };
        responses: {
            /** @description The objection, SUBMITTED. One per violation, APPROVED violations only, until `objection_deadline` (inclusive); later = 409 `objection_deadline: OBJECTION_DEADLINE_PASSED`. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Objection"];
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
    withdrawMyObjection: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The objection, WITHDRAWN (only while SUBMITTED). The penalty then proceeds. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Objection"];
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
    submitMyViolationStatement: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["StatementInput"];
            };
        };
        responses: {
            /** @description The caller's written statement (his defence) on a PENDING_APPROVAL violation; once only. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MyViolation"];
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
    getMyViolationTimeline: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                violation_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The ordered events of one of the caller's own violations; 404 for anyone else's. No investigation notes. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViolationTimeline"];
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
    listCompanyEntryNames: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The names the company made for additions and deductions, with their use. Needs payroll.run.manage. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CompanyEntryNameList"];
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
    updateCompanyEntryName: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description `code` of the name. */
                code: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CompanyEntryNamePatch"];
            };
        };
        responses: {
            /** @description The name after the change. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CompanyEntryName"];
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
    getEmployeePay: {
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
            /** @description The employee's contract components in force today and his recurring components. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeePay"];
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
    createPayComponent: {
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
                "application/json": components["schemas"]["PayComponentInput"];
            };
        };
        responses: {
            /** @description The created recurring component. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayComponent"];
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
    getEmployeePayHistory: {
        parameters: {
            query?: {
                /** @description Calendar year of the payroll months, 2000–2100; default the newest year with data, else this year (Saudi time). */
                year?: number;
            };
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One employee's payroll months of a year: his one-off entries and his payslip totals, with the total of the LOCKED months. Needs payroll.run.read. 404 unknown employee. A former employee keeps his history; a year without data answers with no months. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayHistory"];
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
    suggestPayrollEntryNames: {
        parameters: {
            query: {
                /** @description ADDITION or DEDUCTION; OVERTIME has no names (`kind` NOT_ALLOWED). */
                kind: "ADDITION" | "DEDUCTION" | "OVERTIME";
                /** @description The letters typed so far (at most 60 characters); spelling variants find the same names. Omit for all. */
                q?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description What an addition or a deduction may be called: the listed types, then the company's remembered names. Needs payroll.run.manage. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EntryNameList"];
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
    listGosiRates: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every GOSI rate version, by regime then newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GosiRateList"];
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
    createGosiRate: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["GosiRateInput"];
            };
        };
        responses: {
            /** @description The new rate version. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GosiRate"];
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
    getPayrollMonthCheck: {
        parameters: {
            query: {
                legal_entity_id: string;
                /** @description `YYYY-MM`. */
                month: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Everyone whose salary would not be paid, or not rightly, with all reasons and where each is repaired. Needs payroll.run.read. Uses the calculation itself and keeps nothing, with or without a run; takes as long as a calculation. 404 unknown legal entity. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollMonthCheck"];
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
    getPayrollMonthState: {
        parameters: {
            query: {
                legal_entity_id: string;
                /** @description `YYYY-MM`. */
                month: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The steps of the month, whom each waits for, and the next one. Needs payroll.run.read. Calculates nothing. 404 unknown legal entity. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollMonthState"];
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
    deletePayComponent: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                component_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted (calculated payslips keep their lines). */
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
    listPayrollRuns: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                legal_entity_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                status?: "DRAFT" | "CALCULATED" | "REVIEWED" | "APPROVED" | "LOCKED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of payroll runs, newest month first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollRunPage"];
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
    createPayrollRun: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PayrollRunInput"];
            };
        };
        responses: {
            /** @description The new DRAFT run. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollRun"];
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
    getPayrollRun: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The run with its totals. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollRun"];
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
    calculatePayrollRun: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The run, CALCULATED, with fresh payslips and totals. Also reopens a REVIEWED run whose approval request is RETURNED; any other run that is not open: 409 `status` RUN_NOT_OPEN. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollRun"];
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
    getPayrollRunColumns: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One column per item that occurs in the run's payslips, with its total. Needs payroll.run.read. 404 unknown run; no columns before the first calculation. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunColumns"];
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
    getPayrollComparison: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The run against the same legal entity's run of the previous month, per employee. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunComparison"];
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
    listPayrollEntries: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The run's one-off entries, oldest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunEntryList"];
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
    createPayrollEntry: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RunEntryInput"];
            };
        };
        responses: {
            /** @description The entry (counted at the next calculation). The same idempotency_key again: the entry already stored, nothing new. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunEntry"];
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
    savePayrollEntryFile: {
        parameters: {
            query: {
                /** @description `check` of the answer that showed the rows. */
                check: string;
            };
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/octet-stream": components["schemas"]["FileContent"];
            };
        };
        responses: {
            /** @description The READY rows are entries of the run, all of them. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EntryFileSaved"];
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
    checkPayrollEntryFile: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/octet-stream": components["schemas"]["FileContent"];
            };
        };
        responses: {
            /** @description What saving this file would do, row by row. Nothing is written. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EntryFileCheck"];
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
    downloadRefusedPayrollEntries: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/octet-stream": components["schemas"]["FileContent"];
            };
        };
        responses: {
            /** @description The refused rows of this file as an Excel file, each with its reason in Arabic (attachment, not cached). Nothing is written. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    downloadPayrollEntryTemplate: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The Excel template of an open run: one row per employee, the company's names as a list (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    deletePayrollEntry: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                entry_id: string;
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted, with its files. */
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
    updatePayrollEntry: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                entry_id: string;
                run_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RunEntryUpdate"];
            };
        };
        responses: {
            /** @description The entry as it is now (counted at the next calculation). The same change again answers the same and changes nothing. 404 unknown run or entry; 409 `status` RUN_NOT_OPEN; 409 `expected_version` STALE_VERSION (someone else changed it: read it again); 400 as for a new entry. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunEntry"];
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
    createPayrollEntries: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RunEntriesInput"];
            };
        };
        responses: {
            /** @description The entries, one per employee (counted at the next calculation). All or nothing. The same idempotency_key again: the entries already stored, nothing new. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunEntryList"];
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
    lockPayrollRun: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The run, LOCKED (the manual payroll confirmation). 409 `status` NOT_APPROVED; 409 `run` INPUTS_CHANGED with the same `employee:<code>` details as sending, when the pay would be different now: the run is then back to CALCULATED with `needs_recalculation`, to be calculated and sent again. 409 `run` PAYROLL_BUSY when data it depends on kept changing during the check: nothing was done, try again. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollRun"];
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
    listPayslips: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
            };
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of the run's payslips, by employee code. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayslipPage"];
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
    getPayslip: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One employee's payslip in the run. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Payslip"];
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
    downloadPayslipPdf: {
        parameters: {
            query?: {
                /** @description The PDF language (default `AR`). */
                language?: "AR" | "EN";
            };
            header?: never;
            path: {
                employee_id: string;
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One employee's payslip as a PDF (Arabic or English; attachment, not cached). Any calculated run; a run not locked yet prints a DRAFT banner. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    createPayslipsPdf: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PayslipsPdfInput"];
            };
        };
        responses: {
            /** @description The payslips of chosen employees, or of everyone in the run, as one PDF by employee code (attachment, not cached); each payslip starts a new page. Any calculated run; every page of a run not locked yet says DRAFT. All or nothing. Needs payroll.run.read, like one payslip. 404 unknown run; 409 `status` NOT_CALCULATED (the run has no payslips yet); 400 see PayslipsPdfInput; 429 `employee_ids` BUSY (another file of the company, or too many on the server, is being made: try again in a moment). A file of more than 40 payslips has no accessibility tags. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    reviewPayrollRun: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The run, REVIEWED and waiting in its approval chain (approval_request_id). 409 `status` NOT_CALCULATED; 409 `run` ENTRIES_CHANGED when `needs_recalculation` is true (calculate it again first). 409 `run` INPUTS_CHANGED when the pay would be different now; the run is then marked `needs_recalculation`, and every changed person is one or more details `employee:<code>` with the reason: EMPLOYEE_ADDED, EMPLOYEE_REMOVED, EMPLOYMENT_DATES_CHANGED, WAGE_CHANGED, ATTENDANCE_CHANGED, LEAVE_CHANGED, LOAN_CHANGED, PENALTY_CHANGED, GOSI_CHANGED, PAY_CHANGED (another reason). 409 `run` PAYROLL_BUSY when data it depends on kept changing during the check: nothing was done, try again. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollRun"];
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
    exportWpsFile: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The WPS bank file of an APPROVED or LOCKED run (export only: never sent anywhere; contains IBANs and identity numbers). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WpsFile"];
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
    listEmployeeDrafts: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The people your company has not finished entering, last saved first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeDraftList"];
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
    createEmployeeDraft: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmployeeDraftData"];
            };
        };
        responses: {
            /** @description The saved draft. It is not an employee. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeDraft"];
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
    getEmployeeDraft: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                draft_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The draft with everything entered so far. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeDraft"];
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
    updateEmployeeDraft: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                draft_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmployeeDraftUpdate"];
            };
        };
        responses: {
            /** @description The saved draft; its 30 days start again. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeDraft"];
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
    deleteEmployeeDraft: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                draft_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted for good. */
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
    finishEmployeeDraft: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                draft_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmployeeDraftFinish"];
            };
        };
        responses: {
            /** @description The new employee; the draft is gone. */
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
    listEmployees: {
        parameters: {
            query?: {
                /** @description Only employees whose latest contract ends on or after this day (`YYYY-MM-DD`). */
                contract_end_from?: string;
                /** @description Only employees whose latest contract ends on or before this day (`YYYY-MM-DD`). */
                contract_end_to?: string;
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Only employees of this legal entity. */
                legal_entity_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Only employees who report directly to this employee. */
                manager_id?: string;
                /** @description Only employees of this nationality (ISO 3166-1 alpha-3, e.g. `SAU`). */
                nationality?: string;
                /** @description Only employees of this org unit or any unit below it. */
                org_unit_id?: string;
                /** @description Only employees with this position. */
                position_id?: string;
                /**
                 * @description Part of a name (Arabic or English) or of the employee code, 1–100 characters. A 10-digit
                 *     national ID or iqama number matches that employee exactly.
                 */
                q?: string;
                /** @description Only employees with this status. */
                status?: "ACTIVE" | "INACTIVE";
                /** @description Only employees of this work location. */
                work_location_id?: string;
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
    getEmployeeContact: {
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
            /** @description Business contact data; unknown fields are null. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeContact"];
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
    updateEmployeeContact: {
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
                "application/json": components["schemas"]["EmployeeContactInput"];
            };
        };
        responses: {
            /** @description The saved business contact data. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeContact"];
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
    listDependants: {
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
            /** @description The dependants and why their data is kept. The opening is recorded in the audit log. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DependantList"];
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
    createDependant: {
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
                "application/json": components["schemas"]["DependantInput"];
            };
        };
        responses: {
            /** @description The created dependant. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Dependant"];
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
    updateDependant: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                dependant_id: string;
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DependantInput"];
            };
        };
        responses: {
            /** @description The updated dependant. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Dependant"];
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
    deleteDependant: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                dependant_id: string;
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
    listEmergencyContacts: {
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
            /** @description The emergency contacts in the order to call them. The opening is recorded in the audit log. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmergencyContactList"];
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
    createEmergencyContact: {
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
                "application/json": components["schemas"]["EmergencyContactInput"];
            };
        };
        responses: {
            /** @description The created emergency contact. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmergencyContact"];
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
    updateEmergencyContact: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                contact_id: string;
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmergencyContactInput"];
            };
        };
        responses: {
            /** @description The updated emergency contact. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmergencyContact"];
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
    deleteEmergencyContact: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                contact_id: string;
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
    listEmployeeEmploymentChanges: {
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
            /** @description The present placement and the dated changes, latest date first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmploymentChangeList"];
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
    createEmploymentChange: {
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
                "application/json": components["schemas"]["EmploymentChangeInput"];
            };
        };
        responses: {
            /** @description The change: APPLIED (date up to today) or SCHEDULED. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmploymentChange"];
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
    cancelEmploymentChange: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                change_id: string;
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The cancelled change. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmploymentChange"];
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
    getEmployeeHome: {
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
            /** @description Personal e-mail and home addresses; unknown parts are null. The opening is recorded in the audit log. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeHome"];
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
    updateEmployeeHome: {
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
                "application/json": components["schemas"]["EmployeeHomeInput"];
            };
        };
        responses: {
            /** @description The saved home data. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeHome"];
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
    getEmployeeOverview: {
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
            /** @description The first page of the employee's file. A part you may not read is CLOSED and empty. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeOverview"];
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
    listQualifications: {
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
            /** @description The qualifications, latest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["QualificationList"];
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
    createQualification: {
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
                "application/json": components["schemas"]["QualificationInput"];
            };
        };
        responses: {
            /** @description The created qualification. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Qualification"];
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
    updateQualification: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
                qualification_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["QualificationInput"];
            };
        };
        responses: {
            /** @description The updated qualification. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Qualification"];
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
    deleteQualification: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
                qualification_id: string;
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
    createEmployeeSummaryPdf: {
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
                "application/json": components["schemas"]["PersonSummaryInput"];
            };
        };
        responses: {
            /** @description The chosen parts of the employee's file as an A4 PDF (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    linkEmployeeUser: {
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
                "application/json": components["schemas"]["UserLinkInput"];
            };
        };
        responses: {
            /** @description The employee's own user in this company (null = none). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["UserLink"];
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
    exportEmployees: {
        parameters: {
            query?: {
                /**
                 * @description Column codes separated by commas, in the order of the file. Codes: `EMPLOYEE_CODE`, `NAME_AR`, `NAME_EN`,
                 *     `STATUS`, `LEGAL_ENTITY`, `ORG_UNIT`, `POSITION`, `MANAGER`, `WORK_LOCATION`, `NATIONALITY`, `GENDER`,
                 *     `HIRE_DATE`, `END_DATE`, `CONTRACT_TYPE`, `CONTRACT_END`, `WORK_EMAIL`. Omitted = `EMPLOYEE_CODE`, `NAME_AR`,
                 *     `LEGAL_ENTITY`, `ORG_UNIT`, `POSITION`, `HIRE_DATE`, `STATUS`. An unknown code is 400 `INVALID_VALUE`, a
                 *     repeated one 400 `DUPLICATE`.
                 */
                columns?: string;
                /** @description Only employees whose latest contract ends on or after this day (`YYYY-MM-DD`). */
                contract_end_from?: string;
                /** @description Only employees whose latest contract ends on or before this day (`YYYY-MM-DD`). */
                contract_end_to?: string;
                legal_entity_id?: string;
                /** @description Only employees who report directly to this employee. */
                manager_id?: string;
                /** @description Only employees of this nationality (ISO 3166-1 alpha-3, e.g. `SAU`). */
                nationality?: string;
                /** @description The unit and every unit below it. */
                org_unit_id?: string;
                /** @description Only employees with this position. */
                position_id?: string;
                /** @description Part of a name or of the employee code; a 10-digit national ID or iqama number matches exactly. */
                q?: string;
                status?: "ACTIVE" | "INACTIVE";
                /** @description Only employees of this work location. */
                work_location_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The filtered employee list as an Excel workbook (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    listEmploymentChanges: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Only changes in this state. */
                status?: "SCHEDULED" | "APPLIED" | "CANCELLED" | "FAILED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The company's dated changes, earliest date first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmploymentChangePage"];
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
            query?: {
                /**
                 * @description Only the units where this legal entity has employees (also former ones) and the units above
                 *     them. `active_employee_count` still counts the whole unit. Empty for an unknown entity.
                 */
                legal_entity_id?: string;
            };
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
    setOrgUnitHead: {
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
                "application/json": components["schemas"]["OrgUnitHeadInput"];
            };
        };
        responses: {
            /** @description The org unit with its head. */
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
    listOrgUnitsWithoutHead: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The units, by English name (empty = every unit has a head who can approve). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgUnitWithoutHeadList"];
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
    listMyTeam: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The caller's team. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeamList"];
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
    listWorkLocations: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every work location, active ones first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkLocationList"];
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
    createWorkLocation: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["WorkLocationInput"];
            };
        };
        responses: {
            /** @description The created work location. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkLocation"];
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
    updateWorkLocation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                work_location_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["WorkLocationInput"];
            };
        };
        responses: {
            /** @description The updated work location. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkLocation"];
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
    listReports: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The reports you may open (the report menu); 403 when you may open none. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReportCatalog"];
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
    getAttendanceReport: {
        parameters: {
            query?: {
                /** @description Start of the period (`YYYY-MM-DD`); see the operation for the default. */
                from?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description End of the period; see the operation for the default and the longest period. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Per employee: late days / minutes, absent days, worked minutes, leave and missing punches of the period (default: the month of yesterday up to yesterday; at most 62 days), computed up to yesterday. Needs reports.attendance.read. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AttendanceReport"];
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
    exportAttendanceReport: {
        parameters: {
            query?: {
                /** @description Start of the period (`YYYY-MM-DD`); see the operation for the default. */
                from?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description End of the period; see the operation for the default and the longest period. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The attendance report as an Excel workbook (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    getDisciplineReport: {
        parameters: {
            query?: {
                /** @description Start of the period (`YYYY-MM-DD`); see the operation for the default. */
                from?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description End of the period; see the operation for the default and the longest period. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Violations that occurred in the period (default 1 January up to today; at most 366 days) by status, penalty and type, and per employee, with the approved money penalties; never the investigation text. Needs reports.discipline.read AND discipline.violation.read. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DisciplineReport"];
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
    exportDisciplineReport: {
        parameters: {
            query?: {
                /** @description Start of the period (`YYYY-MM-DD`); see the operation for the default. */
                from?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description End of the period; see the operation for the default and the longest period. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The discipline report as an Excel workbook (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    getEosLiabilityReport: {
        parameters: {
            query?: {
                /** @description The liability is computed as if the employment ended on this day (`YYYY-MM-DD`); default today. */
                as_of?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Per employee employed on `as_of`: the Art. 84 award (as if the employer ended the contract that day) and the unused annual leave encashment, with the settlement calculation; loans and custody not deducted. Needs reports.eos.read AND eos.settlement.read. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EosLiabilityReport"];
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
    exportEosLiabilityReport: {
        parameters: {
            query?: {
                /** @description The liability is computed as if the employment ended on this day (`YYYY-MM-DD`); default today. */
                as_of?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The EOS liability report as an Excel workbook (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    getExpiringDocumentsReport: {
        parameters: {
            query?: {
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description Days ahead, 1–365 (default 90). Expired documents are always included. */
                within_days?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Identity documents expiring within the window or expired, and contract / probation ends (up to a year back), of active employees; never a document number. Needs reports.documents.read. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExpiringDocumentsReport"];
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
    exportExpiringDocumentsReport: {
        parameters: {
            query?: {
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description Days ahead, 1–365 (default 90). Expired documents are always included. */
                within_days?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The expiring documents report as an Excel workbook (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    getHeadcountReport: {
        parameters: {
            query?: {
                /** @description Count the employees employed on this day (`YYYY-MM-DD`); default today (Saudi time). */
                as_of?: string;
                /** @description Start of the hires / leavers period; default the first day of the month 11 months before `as_of`. */
                from?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description End of the period (at most 731 days after `from`); default `as_of`. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Employees on `as_of` by legal entity, department, position, nationality group and gender; monthly hires and leavers; the Saudi share (a plain share, not a Nitaqat figure). Needs reports.headcount.read. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HeadcountReport"];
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
    exportHeadcountReport: {
        parameters: {
            query?: {
                /** @description Count the employees employed on this day (`YYYY-MM-DD`); default today (Saudi time). */
                as_of?: string;
                /** @description Start of the hires / leavers period; default the first day of the month 11 months before `as_of`. */
                from?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description End of the period (at most 731 days after `from`); default `as_of`. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The headcount report as an Excel workbook (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    getLeaveReport: {
        parameters: {
            query?: {
                /** @description The balances are computed for this day (`YYYY-MM-DD`); default today (Saudi time). */
                as_of?: string;
                /** @description Start of the usage period; default 1 January of the `as_of` year. */
                from?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description End of the usage period (at most 366 days); default `as_of`. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Per employee and leave type with a balance: the balance on `as_of` and the days of approved requests starting in the period. Needs reports.leave.read. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LeaveReport"];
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
    exportLeaveReport: {
        parameters: {
            query?: {
                /** @description The balances are computed for this day (`YYYY-MM-DD`); default today (Saudi time). */
                as_of?: string;
                /** @description Start of the usage period; default 1 January of the `as_of` year. */
                from?: string;
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description End of the usage period (at most 366 days); default `as_of`. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The leave report as an Excel workbook (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    getLoansReport: {
        parameters: {
            query?: {
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every ACTIVE loan and salary advance with what is repaid and still open. Needs reports.loans.read AND loans.loan.read. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LoansReport"];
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
    exportLoansReport: {
        parameters: {
            query?: {
                legal_entity_id?: string;
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The loans report as an Excel workbook (attachment, not cached). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    getPayrollReport: {
        parameters: {
            query: {
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description The payroll run (its legal entity and month). */
                run_id: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A run's stored payslips summed: totals, by pay component, GOSI shares, by department and per employee. Needs reports.payroll.read AND payroll.run.read; only payslips of employees in both scopes count. 404 unknown run. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PayrollReport"];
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
    createPayrollHandoverPdf: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["HandoverInput"];
            };
        };
        responses: {
            /** @description The salary handover sheet of an APPROVED or LOCKED run as an A4 PDF (attachment, not cached). Locked = with signature and date; approved = a review copy without them. Never says a salary was paid; no identity number, IBAN or note. Needs reports.payroll.read AND payroll.run.read. 404 unknown run; 409 `status` RUN_NOT_APPROVED; 400 see HandoverInput. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    createPayrollHandoverXlsx: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["HandoverInput"];
            };
        };
        responses: {
            /** @description The same people, order and totals as the PDF list as an Excel workbook (attachment, not cached; always Arabic, always the list). Same permissions and refusals. Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    exportPayrollReport: {
        parameters: {
            query: {
                /** @description A department: the org unit and every unit below it. */
                org_unit_id?: string;
                /** @description The payroll run (its legal entity and month). */
                run_id: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The payroll report as an Excel workbook (attachment, not cached; no IBAN or identity number). Audited. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    getSettingsHub: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The visible sections with their status. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SettingsHub"];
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
    getSettingsSetup: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The checklist. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SettingsSetup"];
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
    getTaskProgress: {
        parameters: {
            query: {
                /** @description The approval request. */
                request_id: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The two numbers. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskProgress"];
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
    listTaskRuleRuns: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                rule_id?: string;
                /** @description The request the event was about. */
                source_ref?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One page of runs, newest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskRuleRunPage"];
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
    listTaskRules: {
        parameters: {
            query?: {
                /** @description Only the rules that act on an approved request of this type (rules for every type, and of its module's own event such as LEAVE_APPROVED, included). */
                request_type_code?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The rules and the event catalog. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskRuleList"];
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
    createTaskRule: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskRuleInput"];
            };
        };
        responses: {
            /** @description The new rule. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskRule"];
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
    updateTaskRule: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                rule_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskRuleInput"];
            };
        };
        responses: {
            /** @description The edited rule. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskRule"];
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
    stopTaskSeries: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                series_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The stopped series. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskSeries"];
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
    listTaskTemplates: {
        parameters: {
            query?: {
                include_archived?: boolean;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Templates by name. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskTemplateList"];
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
    createTaskTemplate: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskTemplateInput"];
            };
        };
        responses: {
            /** @description The new template. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskTemplate"];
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
    updateTaskTemplate: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                template_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskTemplateInput"];
            };
        };
        responses: {
            /** @description The edited template. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskTemplate"];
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
    archiveTaskTemplate: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                template_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The archived template. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskTemplate"];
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
    listTasks: {
        parameters: {
            query?: {
                assignee_membership_id?: string;
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description OVERDUE, TODAY, THIS_WEEK (today + 6 days) or NONE (no due date), in the company's timezone. */
                due?: "OVERDUE" | "TODAY" | "THIS_WEEK" | "NONE";
                due_from?: string;
                due_to?: string;
                /** @description Also DONE and CANCELLED tasks (ignored when `state` is given). */
                include_closed?: boolean;
                /** @description Tasks whose subject employee works in this legal entity. */
                legal_entity_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Only tasks waiting in a role pool (nobody took them). */
                pool_only?: boolean;
                priority?: "LOW" | "NORMAL" | "HIGH" | "URGENT";
                proof_mode?: "RECORD" | "CHECKLIST" | "SELF";
                /** @description Title, task number (`TSK-…`) or subject name; 1–100 characters. */
                q?: string;
                record_id?: string;
                /** @description With `record_id`, the tasks linked to one record (the «المهام المرتبطة» panel). */
                record_type?: "REQUEST" | "LEAVE_REQUEST" | "LOAN" | "CUSTODY_ASSIGNMENT" | "LETTER" | "VIOLATION" | "PAYROLL_RUN" | "EOS_SETTLEMENT" | "IDENTITY_DOCUMENT" | "EMPLOYEE";
                source?: "MANUAL" | "REQUEST" | "LEAVE" | "LOAN" | "CUSTODY" | "LETTER" | "VIOLATION" | "PAYROLL" | "ONBOARDING" | "OFFBOARDING" | "DOCUMENT";
                state?: "OPEN" | "IN_PROGRESS" | "WAITING" | "DONE" | "CANCELLED";
                subject_employee_id?: string;
                view?: "MINE" | "GIVEN" | "ALL" | "RECEIVED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One page of tasks. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskPage"];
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
    createTask: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewTaskInput"];
            };
        };
        responses: {
            /** @description The new task; the assignee (or every pool member) is notified (TASK_ASSIGNED). */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    getTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The task with its checklist, linked record summary and the actions the caller may take. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    updateTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskUpdateInput"];
            };
        };
        responses: {
            /** @description The edited task. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    cancelTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskActionInput"];
            };
        };
        responses: {
            /** @description The task, CANCELLED; the assignee is notified (TASK_CANCELLED). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    replaceTaskChecklist: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskChecklistInput"];
            };
        };
        responses: {
            /** @description The task with the new checklist. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    tickTaskChecklistItem: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                item_id: string;
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskChecklistTickInput"];
            };
        };
        responses: {
            /** @description The task. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    closeTaskUnproven: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskActionInput"];
            };
        };
        responses: {
            /** @description The task, DONE (closed_as UNPROVEN). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    listTaskComments: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
            };
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Comments, oldest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskCommentPage"];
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
    addTaskComment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskCommentInput"];
            };
        };
        responses: {
            /** @description The new comment. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskComment"];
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
    deleteTaskComment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                comment_id: string;
                task_id: string;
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
    editTaskComment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                comment_id: string;
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskCommentUpdateInput"];
            };
        };
        responses: {
            /** @description The edited comment. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskComment"];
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
    completeTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskDoneInput"];
            };
        };
        responses: {
            /** @description The task, DONE (closed_as SELF); the creator is notified (TASK_DONE). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    listTaskEvents: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
            };
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The timeline, oldest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskEventPage"];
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
    reassignTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskReassignInput"];
            };
        };
        responses: {
            /** @description The reassigned task; the new and the old assignee are notified. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    remindTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskActionInput"];
            };
        };
        responses: {
            /** @description The task (`last_reminded_at` set). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    reopenTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskActionInput"];
            };
        };
        responses: {
            /** @description The task, OPEN again. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    startTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskActionInput"];
            };
        };
        responses: {
            /** @description The task, IN_PROGRESS. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    takeTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskActionInput"];
            };
        };
        responses: {
            /** @description The task, now assigned to the caller. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    waitTask: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                task_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskActionInput"];
            };
        };
        responses: {
            /** @description The task, WAITING. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Task"];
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
    listTaskAssignees: {
        parameters: {
            query?: {
                /** @description Name or employee code, 1–100 characters. */
                q?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The people (and role pools) the caller may give a task to. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskAssigneeOptions"];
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
    bulkUpdateTasks: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TaskBulkInput"];
            };
        };
        responses: {
            /** @description One result per id. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskBulkResult"];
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
    getTaskReport: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Figures of the period and the tasks closed without proof. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskReport"];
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
    getTaskSummary: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Counts for the attention chips, the nav badge and the Today tiles. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TaskSummary"];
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
    getAttendanceSummary: {
        parameters: {
            query: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description `YYYY-MM`. */
                month: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Monthly totals per employee in your scope, by employee id. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AttendanceSummary"];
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
    listAttendanceCorrections: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description One employee (scope-checked). Omit: the whole company with a company-wide `time.attendance.read`, otherwise your own corrections. */
                employee_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                status?: "PENDING" | "APPROVED" | "REJECTED" | "CANCELLED";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of attendance corrections, newest work date first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AttendanceCorrectionPage"];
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
    submitAttendanceCorrection: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CorrectionInput"];
            };
        };
        responses: {
            /** @description The correction, PENDING in its approval chain. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AttendanceCorrection"];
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
    getAttendanceCorrection: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                correction_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The attendance correction. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AttendanceCorrection"];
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
    listEmployeeRules: {
        parameters: {
            query?: {
                employee_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The rules, newest start first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeRuleList"];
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
    createEmployeeRule: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmployeeRuleInput"];
            };
        };
        responses: {
            /** @description The created rule. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeRule"];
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
    updateEmployeeRule: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                rule_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmployeeRuleDetails"];
            };
        };
        responses: {
            /** @description The updated rule. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeRule"];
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
    deleteEmployeeRule: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                rule_id: string;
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
    getEmployeeAttendance: {
        parameters: {
            query: {
                from: string;
                /** @description Inclusive; at most 62 days after `from`. Days are computed up to yesterday. */
                to: string;
            };
            header?: never;
            path: {
                employee_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The employee's computed days (up to yesterday) and their totals. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EmployeeAttendance"];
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
    listWorkPatterns: {
        parameters: {
            query?: {
                /** @description Also list deactivated patterns (default false). */
                include_inactive?: boolean;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The patterns with today's people count and their labour-law warnings. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkPatternList"];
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
    createWorkPattern: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["WorkPatternInput"];
            };
        };
        responses: {
            /** @description The created pattern. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkPattern"];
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
    getWorkPattern: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                pattern_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The full pattern with today's people count. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkPattern"];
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
    updateWorkPattern: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                pattern_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["WorkPatternInput"];
            };
        };
        responses: {
            /** @description The pattern as it applies from `apply_from`. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkPattern"];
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
    activateWorkPattern: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                pattern_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The active pattern. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkPattern"];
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
    deactivateWorkPattern: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                pattern_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The deactivated pattern. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WorkPattern"];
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
    listPunches: {
        parameters: {
            query: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                employee_id: string;
                /** @description First Saudi date (`YYYY-MM-DD`). */
                from: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Last Saudi date, inclusive; at most 62 days after `from`. */
                to: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description An employee's punches between two Saudi dates, oldest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PunchPage"];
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
    createPunch: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PunchInput"];
            };
        };
        responses: {
            /** @description The recorded punch (source MANUAL). */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PunchRecord"];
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
    importPunches: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PunchImportInput"];
            };
        };
        responses: {
            /** @description What the import did. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PunchImportResult"];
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
    getRoster: {
        parameters: {
            query: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                from: string;
                include_drafts?: boolean;
                legal_entity_id?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description This unit and its sub-units. */
                org_unit_id?: string;
                /** @description Part of the employee code or name. */
                q?: string;
                /** @description Employees with this pattern on at least one date of the range. */
                shift_id?: string;
                /** @description Inclusive; at most 62 days after `from`. */
                to: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description One row per employee, one day per date. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Roster"];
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
    createRosterChanges: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RosterChangeInput"];
            };
        };
        responses: {
            /** @description The created draft assignments. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RosterChangeResult"];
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
    deleteRosterChange: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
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
    discardRosterDrafts: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RosterScopeInput"];
            };
        };
        responses: {
            /** @description How many drafts were deleted. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RosterDiscardResult"];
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
    exportRoster: {
        parameters: {
            query: {
                from: string;
                legal_entity_id?: string;
                org_unit_id?: string;
                q?: string;
                shift_id?: string;
                /** @description Inclusive; at most 62 days after `from`. */
                to: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The CSV file. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RosterExport"];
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
    publishRoster: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RosterPublishInput"];
            };
        };
        responses: {
            /** @description The batch. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RosterPublishResult"];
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
    previewRosterPublish: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RosterScopeInput"];
            };
        };
        responses: {
            /** @description The changes and warnings. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RosterPublishPreview"];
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
    unpublishRoster: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RosterUnpublishInput"];
            };
        };
        responses: {
            /** @description How many were returned to draft. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RosterUnpublishResult"];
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
    listTimeSheetDifferences: {
        parameters: {
            query: {
                /** @description Only those added to the sheet of this month (`YYYY-MM`); use it with `status=ADDED`. */
                added_to_month?: string;
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                legal_entity_id: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Days of this month only (`YYYY-MM`). */
                month?: string;
                /** @description One status only (default PENDING). */
                status?: "PENDING" | "ADDED" | "IGNORED" | "SETTLED_OUTSIDE" | "VOID";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of differences. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetDifferencePage"];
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
    getTimeSheetDifference: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                difference_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The difference as it is now, settled or not. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetDifference"];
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
    decideTimeSheetDifference: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                difference_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SheetDifferenceInput"];
            };
        };
        responses: {
            /** @description The decided difference. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetDifference"];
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
    listTimeSheets: {
        parameters: {
            query: {
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The sheets, by English name. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TimeSheetList"];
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
    getTimeSheet: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The sheet. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TimeSheet"];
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
    confirmTimeSheet: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SheetConfirmInput"];
            };
        };
        responses: {
            /** @description The confirmed version. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetChange"];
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
    decideTimeSheetItems: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SheetDecisionsInput"];
            };
        };
        responses: {
            /** @description The result of each decision, in the order sent. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetDecisionsResult"];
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
    undoTimeSheetDecision: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                decision_id: string;
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Undone. */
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
    listTimeSheetEmployees: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description People of this org unit and the units below it. */
                org_unit_id?: string;
                /** @description Employee code or name, 1–100 characters. */
                q?: string;
                /** @description One state only. */
                state?: "NEEDS_DECISION" | "CLEAR" | "EXCLUDED";
            };
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of the people on the sheet. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetEmployeePage"];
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
    excludeFromTimeSheet: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SheetExclusionInput"];
            };
        };
        responses: {
            /** @description The exclusion in force. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetExclusion"];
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
    includeInTimeSheet: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                employee_id: string;
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Back on the sheet. */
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
    getTimeSheetHistory: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The history; empty before the first event. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetHistory"];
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
    listTimeSheetItems: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description One person. */
                employee_id?: string;
                /** @description DECIDE (default) or POLICY. Ignored when `type` is given. */
                group?: "DECIDE" | "POLICY";
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Rows with this answer of the manager. */
                opinion?: "DID_NOT_ATTEND" | "WORKED_OR_EXCUSED" | "ASSIGNED" | "NOT_ASSIGNED";
                /** @description People of this org unit and the units below it. */
                org_unit_id?: string;
                /** @description Employee code or name, 1–100 characters. */
                q?: string;
                /** @description DATE (default) = by type, then oldest day first; EMPLOYEE = all rows of one person together. */
                sort?: "DATE" | "EMPLOYEE";
                /** @description OPEN = waits for a decision; DECIDED = a decision in force; SETTLED = settled without one (company policy or the work pattern). */
                state?: "OPEN" | "DECIDED" | "SETTLED";
                /** @description One type only. */
                type?: "ABSENCE" | "LEAVE_PENDING" | "MISSING_PUNCH" | "OVERTIME" | "CORRECTION_PENDING" | "NO_PATTERN" | "POLICY";
            };
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of rows and the number of rows that match. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetItemPage"];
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
    giveTimeSheetOpinion: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SheetOpinionInput"];
            };
        };
        responses: {
            /** @description The answer as stored. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetOpinion"];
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
    downloadTimeSheetPdf: {
        parameters: {
            query?: {
                /** @description People of this org unit and the units below it. */
                org_unit_id?: string;
                /** @description Employee code or name, 1–100 characters. */
                q?: string;
            };
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The sheet as an A4 PDF, landscape, in Arabic (attachment, not cached). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/pdf": components["schemas"]["PdfDocument"];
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
    reopenTimeSheet: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SheetReopenInput"];
            };
        };
        responses: {
            /** @description The sheet is open again. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetChange"];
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
    reviewTimeSheetTeam: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description What was recorded. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SheetTeamReviewResult"];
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
    downloadTimeSheetXlsx: {
        parameters: {
            query?: {
                /** @description People of this org unit and the units below it. */
                org_unit_id?: string;
                /** @description Employee code or name, 1–100 characters. */
                q?: string;
            };
            header?: never;
            path: {
                legal_entity_id: string;
                /** @description `YYYY-MM`, at most the current month. */
                month: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The sheet as an Excel workbook, in Arabic (attachment, not cached). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": components["schemas"]["XlsxWorkbook"];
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
    listShiftAssignments: {
        parameters: {
            query?: {
                employee_id?: string;
                org_unit_id?: string;
                shift_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Shift assignments, newest first (at most 1000). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ShiftAssignmentList"];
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
    createShiftAssignment: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ShiftAssignmentInput"];
            };
        };
        responses: {
            /** @description The created assignment. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ShiftAssignment"];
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
    deleteShiftAssignment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                assignment_id: string;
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
    listShifts: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Every shift of the company, by code. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ShiftList"];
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
    createShift: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ShiftInput"];
            };
        };
        responses: {
            /** @description The created shift. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Shift"];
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
    updateShift: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                shift_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ShiftDetails"];
            };
        };
        responses: {
            /** @description The updated shift (past days are computed with it too). */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Shift"];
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
    listTodayAbsences: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Approved leave covering today and this week. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Absences"];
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
    listTodayAlerts: {
        parameters: {
            query?: {
                /** @description `page.next_cursor` of the previous page; omit for the first page. */
                cursor?: string;
                /** @description Page size, 1–200 (default 50). */
                limit?: number;
                /** @description Only alerts you have not read yet (default false). Dismissed alerts are never listed. */
                unread_only?: boolean;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Alerts in your scope you have not dismissed, soonest due date first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AlertPage"];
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
    dismissTodayAlert: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                alert_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Dismissed (for you only); it is no longer listed. */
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
    markTodayAlertRead: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                alert_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Marked as read (for you only). */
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
    listTodayContracts: {
        parameters: {
            query?: {
                /** @description Days ahead, 1–365 (default 90). */
                within_days?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Contract ends and probation ends in the window, soonest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ContractDateList"];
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
    listTodayDocuments: {
        parameters: {
            query?: {
                document_type?: "NATIONAL_ID" | "IQAMA" | "PASSPORT" | "BORDER_NUMBER" | "WORK_PERMIT" | "DRIVING_LICENSE" | "HEALTH_CERTIFICATE" | "OTHER";
                /** @description Days ahead, 1–365 (default 90). Already expired documents are always included. */
                within_days?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Identity documents expiring in the window or already expired, soonest first. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExpiringDocumentList"];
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
    getTodayHeadcount: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Active employees in your scope per legal entity and org unit. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Headcount"];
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
    listTodayPeopleEvents: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description New hires and (when the company enabled them) birthdays of this week. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PeopleEvents"];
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
    getTodaySummary: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The board's counters for the people in your scope. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodaySummary"];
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
