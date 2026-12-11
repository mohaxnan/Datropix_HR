import type { ApiClient } from '@datropix/api-client';
import type { Client } from 'openapi-fetch';
import type { ExpiryWindow, TodayPaths } from './todayContract';

/**
 * The generated client, seen with the draft `/v1/today/*` paths (todayContract.ts). Same instance,
 * so requests keep the base URL, session cookie and CSRF header of every other call.
 */
function today(client: ApiClient): Client<TodayPaths> {
  return client as unknown as Client<TodayPaths>;
}

/** How many rows each board card shows; the card links to the full list for more. */
export const TODAY_CARD_LIMIT = 8;
export const NEW_HIRE_WINDOW_DAYS = 30;
export const CONTRACT_ENDING_WINDOW_DAYS = 30;
export const ALERTS_PAGE_SIZE = 20;

type Result<T> = { data?: T; error?: unknown; response: Response };

/**
 * The board is built on a DRAFT contract: a 2xx body without the fields a card reads is turned into
 * a failed call (the card shows its error state) instead of crashing the page.
 */
async function checked<T>(call: Promise<Result<T>>, ...keys: string[]): Promise<Result<T>> {
  const result = await call;
  if (!result.response.ok) return result;
  const body = result.data as Record<string, unknown> | undefined;
  if (body && typeof body === 'object' && keys.every((key) => body[key] !== undefined && body[key] !== null)) return result;
  return {
    error: { error: { code: 'INTERNAL', message: 'unexpected response shape', request_id: null, details: [] } },
    response: new Response(null, { status: 502, headers: result.response.headers }),
  };
}

/** Every "Today" call (PROTOCOL §4: through the generated client). */
export const todayApi = {
  expiringDocuments: (client: ApiClient, withinDays: ExpiryWindow) =>
    checked(
      today(client).GET('/v1/today/expiring-documents', {
        params: { query: { within_days: withinDays, limit: TODAY_CARD_LIMIT } },
      }),
      'counts',
      'items',
    ),
  contractEndings: (client: ApiClient) =>
    checked(
      today(client).GET('/v1/today/contract-endings', {
        params: { query: { within_days: CONTRACT_ENDING_WINDOW_DAYS, limit: TODAY_CARD_LIMIT } },
      }),
      'items',
    ),
  approvals: (client: ApiClient) =>
    checked(
      today(client).GET('/v1/today/approvals', { params: { query: { limit: TODAY_CARD_LIMIT } } }),
      'pending_count',
      'overdue_count',
      'items',
    ),
  onLeave: (client: ApiClient) => checked(today(client).GET('/v1/today/on-leave'), 'today', 'later_this_week'),
  newHires: (client: ApiClient) =>
    checked(
      today(client).GET('/v1/today/new-hires', {
        params: { query: { within_days: NEW_HIRE_WINDOW_DAYS, limit: TODAY_CARD_LIMIT } },
      }),
      'items',
    ),
  headcount: (client: ApiClient) =>
    checked(today(client).GET('/v1/today/headcount'), 'total', 'by_legal_entity', 'by_org_unit'),
  alerts: (client: ApiClient, cursor?: string) =>
    checked(
      today(client).GET('/v1/today/alerts', {
        params: { query: cursor ? { limit: ALERTS_PAGE_SIZE, cursor } : { limit: ALERTS_PAGE_SIZE } },
      }),
      'unread_count',
      'items',
      'page',
    ),
  markAlertRead: (client: ApiClient, alertId: string) =>
    checked(
      today(client).POST('/v1/today/alerts/{alert_id}/read', { params: { path: { alert_id: alertId } } }),
      'alert_id',
    ),
  /** 204 has no body: success is the status alone (reported as `data: true` for `callApi`). */
  dismissAlert: async (client: ApiClient, alertId: string): Promise<Result<true>> => {
    const result = await today(client).POST('/v1/today/alerts/{alert_id}/dismiss', {
      params: { path: { alert_id: alertId } },
    });
    return result.response.ok ? { data: true, response: result.response } : { error: result.error, response: result.response };
  },
};
