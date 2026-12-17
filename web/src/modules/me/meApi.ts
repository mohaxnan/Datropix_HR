import type { ApiClient } from '@datropix/api-client';
import type { PdfLanguage, SalaryAnswerInput, ViolationStatus } from './meTypes';

export const ME_PAGE_SIZE = 50;

/** Every self-service call (PROTOCOL §4: the generated client only). The server answers for the caller only. */
export const meApi = {
  summary: (client: ApiClient) => client.GET('/v1/me/summary'),
  payslips: (client: ApiClient, query: { cursor?: string } = {}) =>
    client.GET('/v1/me/payslips', {
      params: { query: { limit: ME_PAGE_SIZE, ...(query.cursor ? { cursor: query.cursor } : {}) } },
    }),
  payslip: (client: ApiClient, runId: string) => client.GET('/v1/me/payslips/{run_id}', { params: { path: { run_id: runId } } }),
  /** Whether my salary arrived (T-0150). `expected_version` = `payment.version` of what was on the screen. */
  answerSalary: (client: ApiClient, runId: string, body: SalaryAnswerInput) =>
    client.POST('/v1/me/payslips/{run_id}/receipt', { params: { path: { run_id: runId } }, body }),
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
  /** One of my violations (404 for anyone else's) — never the investigation notes. */
  violation: (client: ApiClient, id: string) => client.GET('/v1/me/violations/{violation_id}', { params: { path: { violation_id: id } } }),
  violationTimeline: (client: ApiClient, id: string) =>
    client.GET('/v1/me/violations/{violation_id}/timeline', { params: { path: { violation_id: id } } }),
  /** My written statement (once, inside the window). */
  submitStatement: (client: ApiClient, id: string, text: string) =>
    client.POST('/v1/me/violations/{violation_id}/statement', { params: { path: { violation_id: id } }, body: { text } }),
  /** "I have read the decision" — not agreement. */
  acknowledge: (client: ApiClient, id: string) => client.POST('/v1/me/violations/{violation_id}/acknowledge', { params: { path: { violation_id: id } } }),
  /** One objection per case, until `objection_deadline`. */
  fileObjection: (client: ApiClient, id: string, text: string) =>
    client.POST('/v1/me/violations/{violation_id}/objection', { params: { path: { violation_id: id } }, body: { text } }),
  withdrawObjection: (client: ApiClient, id: string) =>
    client.POST('/v1/me/violations/{violation_id}/objection/withdraw', { params: { path: { violation_id: id } } }),
};
