import { render } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { createI18n } from '@/app/i18n';
import { AppProviders } from '@/app/providers';
import { type Permissions, PermissionsProvider, UNKNOWN_PERMISSIONS } from '@/lib/permissions';
import { createStubApiClient, jsonResponse } from './apiStub';

/** A request the screen made, as the server would see it. */
export interface SeenRequest {
  method: string;
  path: string;
  query: URLSearchParams;
  headers: Headers;
  body: unknown;
}

type Handler = (request: SeenRequest, callIndex: number) => Response | Promise<Response>;

/**
 * A fake API behind the REAL generated client: `"GET /v1/tenancy/settings"` → handler. Unknown routes
 * answer 404 in the contract error format. Every request is recorded in `requests`.
 */
export function fakeApi(handlers: Record<string, Handler>) {
  const requests: SeenRequest[] = [];
  const calls = new Map<string, number>();
  const client = createStubApiClient(async (request) => {
    const url = new URL(request.url);
    const text = await request.text();
    const seen: SeenRequest = {
      method: request.method,
      path: url.pathname,
      query: url.searchParams,
      headers: request.headers,
      body: text ? JSON.parse(text) : undefined,
    };
    requests.push(seen);
    const route = `${request.method} ${url.pathname}`;
    const handler = handlers[route];
    const index = calls.get(route) ?? 0;
    calls.set(route, index + 1);
    if (!handler) return errorResponse(404, 'NOT_FOUND');
    return handler(seen, index);
  });
  return { client, requests };
}

/** A contract `ErrorResponse`. */
export function errorResponse(
  status: number,
  code: string,
  details: Array<{ field: string; code: string }> = [],
  requestId = '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f',
): Response {
  return jsonResponse(status, { error: { code, message: 'test', request_id: requestId, details } });
}

export { jsonResponse };

/** Renders a screen with the app providers, a fake API and (optionally) known permissions. */
export function renderScreen(
  ui: ReactNode,
  {
    client,
    permissions = UNKNOWN_PERMISSIONS,
    locale = 'ar',
  }: { client: ReturnType<typeof fakeApi>['client']; permissions?: Permissions; locale?: 'ar' | 'en' },
) {
  const i18n = createI18n();
  void i18n.changeLanguage(locale);
  const user = userEvent.setup();
  const view = render(
    <AppProviders i18n={i18n} apiClient={client}>
      <PermissionsProvider value={permissions}>{ui}</PermissionsProvider>
    </AppProviders>,
  );
  return { ...view, user, i18n };
}
