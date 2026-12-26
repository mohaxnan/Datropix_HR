import { type ApiClient, type Schemas, createApiClient } from '@datropix/api-client';

/** A REAL generated client whose network layer is a stub: tests exercise the client, not a mock of it. */
export function createStubApiClient(respond: (request: Request) => Response | Promise<Response>): ApiClient {
  return createApiClient({ baseUrl: 'http://api.test', fetch: async (request: Request) => respond(request) });
}

export function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
}

export const TEST_TENANT_ID = '11111111-1111-4111-8111-111111111111';
export const OTHER_TENANT_ID = '22222222-2222-4222-8222-222222222222';

/** A synthetic signed-in session (contract `SessionView`); one company unless `memberships` is given. */
export function testSession(overrides: Partial<Schemas['SessionView']> = {}): Schemas['SessionView'] {
  return {
    user_id: '33333333-3333-4333-8333-333333333333',
    tenant_id: TEST_TENANT_ID,
    membership_id: '44444444-4444-4444-8444-444444444444',
    membership_kind: 'MEMBER',
    expires_at: '2030-01-01T00:00:00Z',
    idle_expires_at: '2030-01-01T00:00:00Z',
    csrf_token: 'test-session-csrf',
    memberships: [
      {
        tenant_id: TEST_TENANT_ID,
        tenant_name_ar: 'شركة تجريبية',
        tenant_name_en: 'Demo Co.',
        role_codes: ['owner'],
        mfa_required: false,
      },
    ],
    // T-0140: empty = not known (an older server, or a test that does not care) → the menu falls back to
    // asking GET …/effective-permissions, as before.
    permissions: [],
    ...overrides,
  };
}

/** A healthy API with a signed-in user: `GET /v1/auth/session` → a session, everything else → `/health` OK. */
export function healthyApiClient(): ApiClient {
  return createStubApiClient((request) =>
    new URL(request.url).pathname === '/v1/auth/session'
      ? jsonResponse(200, testSession())
      : jsonResponse(200, { status: 'OK', version: '0.1.0-test' }),
  );
}
