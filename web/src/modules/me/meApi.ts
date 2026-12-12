import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import type { MyPayslipPage, MySummary, PdfLanguage, ViolationPage, ViolationStatus } from './meTypes';

type Init = { params?: { path?: Record<string, string>; query?: Record<string, unknown> }; parseAs?: 'blob' };

/**
 * The generated client seen through the DRAFT `/v1/me/*` paths: the same client instance (base URL,
 * session cookie, CSRF header) — only the path typing waits for the T-0126 contract block.
 * When it lands, this cast goes and the calls below type-check as they are.
 */
interface DraftClient {
  GET<T>(path: string, init?: Init): Promise<ClientResult<T>>;
}

const draft = (client: ApiClient) => client as unknown as DraftClient;

export const ME_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** Every self-service call (PROTOCOL §4: the generated client only). The server answers for the caller only. */
export const meApi = {
  summary: (client: ApiClient) => draft(client).GET<MySummary>('/v1/me/summary'),
  payslips: (client: ApiClient, query: { cursor?: string } = {}) =>
    draft(client).GET<MyPayslipPage>('/v1/me/payslips', { params: { query: compact({ limit: ME_PAGE_SIZE, ...query }) } }),
  /** The PDF of one LOCKED payslip; 404 when not mine / not locked. */
  payslipPdf: (client: ApiClient, runId: string, language: PdfLanguage) =>
    draft(client).GET<Blob>('/v1/me/payslips/{run_id}/pdf', {
      params: { path: { run_id: runId }, query: { language } },
      parseAs: 'blob',
    }),
  violations: (client: ApiClient, query: { status?: ViolationStatus; cursor?: string } = {}) =>
    draft(client).GET<ViolationPage>('/v1/me/violations', { params: { query: compact({ limit: ME_PAGE_SIZE, ...query }) } }),
};
