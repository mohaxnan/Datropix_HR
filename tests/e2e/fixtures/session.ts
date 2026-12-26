import { type BrowserContext, test as base, expect } from '@playwright/test';

// Since T-0095 part B the app shell sits behind the session guard: it asks `GET /v1/auth/session` first and
// shows the shell only for a signed-in user. The E2E suite runs the web dev server WITHOUT the API, so every
// page gets a stubbed signed-in session here. Test-only and fully synthetic (no real person, company or token).
// Shape: contract `SessionView` (contracts/openapi.yaml), same values as web/src/test/apiStub.ts `testSession()`.

const TENANT_ID = '11111111-1111-4111-8111-111111111111';

export const SYNTHETIC_SESSION = {
  user_id: '33333333-3333-4333-8333-333333333333',
  tenant_id: TENANT_ID,
  membership_id: '44444444-4444-4444-8444-444444444444',
  membership_kind: 'MEMBER',
  expires_at: '2030-01-01T00:00:00Z',
  idle_expires_at: '2030-01-01T00:00:00Z',
  csrf_token: 'e2e-synthetic-csrf',
  memberships: [
    {
      tenant_id: TENANT_ID,
      tenant_name_ar: 'شركة تجريبية',
      tenant_name_en: 'Demo Co.',
      role_codes: ['owner'],
      mfa_required: false,
    },
  ],
} as const;

/** Answer `GET /v1/auth/session` with the synthetic session for every page of `context`. */
export async function stubSignedInSession(context: BrowserContext): Promise<void> {
  await context.route('**/v1/auth/session', (route) =>
    route.request().method() === 'GET'
      ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(SYNTHETIC_SESSION) })
      : route.fallback(),
  );
}

/** `test` with a signed-in session on every page (auto fixture), so specs reach the app shell. */
export const test = base.extend<{ signedInSession: void }>({
  signedInSession: [
    async ({ context }, use) => {
      await stubSignedInSession(context);
      await use();
    },
    { auto: true },
  ],
});

export { expect };
