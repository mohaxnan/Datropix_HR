import type { ApiClient, Schemas } from '@datropix/api-client';
import { type ApiFailure, NETWORK_FAILURE, callApi, failureFromResponse } from '@/lib/apiResult';
import { forgetThisTab } from '@/lib/thisTab';
import { forgetAtSignOut } from '@/lib/untilSignOut';
import { browser, isSafeExternalUrl } from './browser';
import { savePendingLogin } from './pendingLogin';
import { CSRF_HEADER, type SessionView } from './session';

export type LoginPurpose = Schemas['LoginPurpose'];

/** The server answered with something we refuse to follow (not an http(s) URL / no CSRF token). */
const BAD_ANSWER: ApiFailure = { kind: 'error', code: 'INTERNAL', requestId: null, details: [] };

/**
 * Leaves for Keycloak: remembers the pre-session CSRF token + where to come back, then loads
 * `authorize_url` (exactly as given). Resolves only when it could NOT leave.
 */
function leaveFor(authorizeUrl: string | null | undefined, csrfToken: string | null | undefined, returnTo: string, tenantId: string | null) {
  if (!isSafeExternalUrl(authorizeUrl) || !csrfToken) return BAD_ANSWER;
  savePendingLogin({ csrfToken, returnTo, tenantId });
  browser.assign(authorizeUrl);
  return null;
}

/** `POST /v1/auth/login` → Keycloak. Returns the failure, or null when the browser is leaving. */
export async function startLogin(client: ApiClient, purpose: LoginPurpose, returnTo: string): Promise<ApiFailure | null> {
  const outcome = await callApi(() => client.POST('/v1/auth/login', { body: { purpose } }));
  if (!outcome.ok) return outcome.failure;
  return leaveFor(outcome.data.authorize_url, outcome.data.csrf_token, returnTo, null);
}

export type InviteAcceptStart = Schemas['InviteAcceptStart'];

/**
 * `POST /v1/auth/invite` with the invite link's token (pre-session; the browser sends `Origin`). Answers the
 * company, the invited address and the Keycloak round trip that accepts it — nothing is followed yet.
 */
export async function openInvite(client: ApiClient, token: string) {
  return callApi(() => client.POST('/v1/auth/invite', { body: { token } }));
}

/** Leaves for Keycloak to accept an invitation; the callback page then opens the session in that company. */
export function continueInvite(start: InviteAcceptStart): ApiFailure | null {
  return leaveFor(start.authorize_url, start.csrf_token, '/', null);
}

export type AuthStep = { kind: 'signed-in'; session: SessionView } | { kind: 'redirecting' } | { kind: 'failed'; failure: ApiFailure };

type AuthResult = Schemas['AuthResult'];

function followAuthResult(result: AuthResult, returnTo: string, tenantId: string | null): AuthStep {
  if (result.result === 'SIGNED_IN' && result.session) return { kind: 'signed-in', session: result.session };
  if (result.result === 'REDIRECT') {
    const failure = leaveFor(result.authorize_url, result.csrf_token, returnTo, tenantId);
    return failure ? { kind: 'failed', failure } : { kind: 'redirecting' };
  }
  return { kind: 'failed', failure: BAD_ANSWER };
}

/**
 * `POST /v1/auth/callback` with the `code` + `state` Keycloak returned, the pre-session CSRF token
 * as `X-CSRF-Token` (AC-C3) and the company when this round trip was a company switch.
 */
export async function completeLogin(
  client: ApiClient,
  input: { code: string; state: string; csrfToken: string; tenantId: string | null; returnTo: string },
): Promise<AuthStep> {
  const outcome = await callApi(() =>
    client.POST('/v1/auth/callback', {
      body: { code: input.code, state: input.state, ...(input.tenantId ? { tenant_id: input.tenantId } : {}) },
      headers: { [CSRF_HEADER]: input.csrfToken },
    }),
  );
  if (!outcome.ok) return { kind: 'failed', failure: outcome.failure };
  return followAuthResult(outcome.data, input.returnTo, input.tenantId);
}

/** `POST /v1/auth/switch` (the session CSRF header is added by the SessionProvider middleware). */
export async function switchCompany(client: ApiClient, tenantId: string, returnTo: string): Promise<AuthStep> {
  const outcome = await callApi(() => client.POST('/v1/auth/switch', { body: { tenant_id: tenantId } }));
  if (!outcome.ok) return { kind: 'failed', failure: outcome.failure };
  return followAuthResult(outcome.data, returnTo, tenantId);
}

/**
 * `POST /v1/auth/logout` → 204 (also when the session had already ended). A 401 means there is no
 * session either, so it counts as signed out too. Returns the failure, or null when signed out.
 */
export async function logout(client: ApiClient): Promise<ApiFailure | null> {
  try {
    const { response, error } = await client.POST('/v1/auth/logout');
    if (response.ok || response.status === 401) {
      forgetAtSignOut();
      forgetThisTab();
      return null;
    }
    return failureFromResponse(response, error);
  } catch {
    return NETWORK_FAILURE;
  }
}
