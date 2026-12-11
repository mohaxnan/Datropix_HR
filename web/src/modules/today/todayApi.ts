import type { ApiClient, Schemas } from '@datropix/api-client';

export type TodaySummary = Schemas['TodaySummary'];
export type TodayAlert = Schemas['Alert'];
export type TodayAlertPage = Schemas['AlertPage'];
export type TodayAbsence = Schemas['AbsenceItem'];
export type TodayEmployeeRef = Schemas['EmployeeRef'];
export type TodayDocument = Schemas['ExpiringDocument'];

/** The expiry windows the documents card offers (days from today; the API takes 1–365). */
export const EXPIRY_WINDOWS = [30, 60, 90] as const;
export type ExpiryWindow = (typeof EXPIRY_WINDOWS)[number];

/** Contract and probation ends shown on the board: the same 90-day horizon as the summary counter. */
export const CONTRACT_WINDOW_DAYS = 90;
/** How many rows a board card lists; the rest is "and N more" + the card's "View all" link. */
export const TODAY_CARD_LIMIT = 8;
export const ALERTS_PAGE_SIZE = 20;

type Result<T> = { data?: T; error?: unknown; response: Response };

/** A 204 has no body: success is the status alone (reported as `data: true` for `callApi`). */
async function noContent(call: Promise<{ error?: unknown; response: Response }>): Promise<Result<true>> {
  const result = await call;
  return result.response.ok ? { data: true, response: result.response } : { error: result.error, response: result.response };
}

/**
 * Each card is its own call: a 2xx body without the fields the card reads (a proxy page, an older API)
 * becomes that card's error state instead of an exception that takes the whole board down.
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

/** Every "Today" call (`/v1/today/*`, T-0119), through the generated client (PROTOCOL §4). */
export const todayApi = {
  summary: (client: ApiClient) => checked(client.GET('/v1/today/summary'), 'as_of', 'approvals'),
  documents: (client: ApiClient, withinDays: ExpiryWindow) =>
    checked(client.GET('/v1/today/documents', { params: { query: { within_days: withinDays } } }), 'items'),
  contracts: (client: ApiClient) =>
    checked(client.GET('/v1/today/contracts', { params: { query: { within_days: CONTRACT_WINDOW_DAYS } } }), 'items'),
  absences: (client: ApiClient) => checked(client.GET('/v1/today/absences'), 'as_of', 'today', 'this_week'),
  peopleEvents: (client: ApiClient) =>
    checked(client.GET('/v1/today/people-events'), 'new_hires', 'birthdays', 'birthdays_enabled'),
  headcount: (client: ApiClient) => checked(client.GET('/v1/today/headcount'), 'total', 'by_legal_entity', 'by_org_unit'),
  alerts: (client: ApiClient, cursor?: string) =>
    checked(
      client.GET('/v1/today/alerts', {
        params: { query: cursor ? { limit: ALERTS_PAGE_SIZE, cursor } : { limit: ALERTS_PAGE_SIZE } },
      }),
      'items',
      'page',
    ),
  markAlertRead: (client: ApiClient, alertId: string) =>
    noContent(client.POST('/v1/today/alerts/{alert_id}/read', { params: { path: { alert_id: alertId } } })),
  dismissAlert: (client: ApiClient, alertId: string) =>
    noContent(client.POST('/v1/today/alerts/{alert_id}/dismiss', { params: { path: { alert_id: alertId } } })),
};

/** An `ExpiringDocument` carries its employee flat; the board's rows take an `EmployeeRef`. */
export function documentEmployee(row: TodayDocument): TodayEmployeeRef {
  return {
    id: row.employee_id,
    employee_code: row.employee_code,
    full_name_ar: row.employee_full_name_ar,
    full_name_en: row.employee_full_name_en,
  };
}
