import type { ApiClient } from '@datropix/api-client';
import type { PdfLanguage, ViolationStatus } from './meTypes';

export const ME_PAGE_SIZE = 50;

/** Every self-service call (PROTOCOL §4: the generated client only). The server answers for the caller only. */
export const meApi = {
  summary: (client: ApiClient) => client.GET('/v1/me/summary'),
  payslips: (client: ApiClient, query: { cursor?: string } = {}) =>
    client.GET('/v1/me/payslips', {
      params: { query: { limit: ME_PAGE_SIZE, ...(query.cursor ? { cursor: query.cursor } : {}) } },
    }),
  /** The PDF of one LOCKED payslip; 404 when not mine / not locked. */
  payslipPdf: (client: ApiClient, runId: string, language: PdfLanguage) =>
    client.GET('/v1/me/payslips/{run_id}/pdf', {
      params: { path: { run_id: runId }, query: { language } },
      parseAs: 'blob',
    }),
  violations: (client: ApiClient, query: { status?: ViolationStatus; cursor?: string } = {}) =>
    client.GET('/v1/me/violations', {
      params: {
        query: {
          limit: ME_PAGE_SIZE,
          ...(query.status ? { status: query.status } : {}),
          ...(query.cursor ? { cursor: query.cursor } : {}),
        },
      },
    }),
};
