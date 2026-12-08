import { type ApiClient, createApiClient } from '@datropix/api-client';

/** A REAL generated client whose network layer is a stub: tests exercise the client, not a mock of it. */
export function createStubApiClient(respond: (request: Request) => Response | Promise<Response>): ApiClient {
  return createApiClient({ baseUrl: 'http://api.test', fetch: async (request: Request) => respond(request) });
}

export function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
}

/** A healthy API: `GET /health` → 200 `{status: "OK"}`. */
export function healthyApiClient(): ApiClient {
  return createStubApiClient(() => jsonResponse(200, { status: 'OK', version: '0.1.0-test' }));
}
