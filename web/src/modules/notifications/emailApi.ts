import type { ApiClient, Schemas } from '@datropix/api-client';

export type EmailSettings = Schemas['EmailSettings'];
export type EmailSettingsUpdate = Schemas['EmailSettingsUpdate'];
export type SmtpServer = Schemas['SmtpServer'];
export type SmtpServerInput = Schemas['SmtpServerInput'];
export type SmtpSecurity = Schemas['SmtpSecurity'];
export type TransportState = Schemas['TransportState'];
export type EmailKindSetting = Schemas['EmailKindSetting'];
export type EmailMode = Schemas['EmailMode'];
export type MailLanguage = Schemas['MailLanguage'];
export type MyEmailPreferences = Schemas['MyEmailPreferences'];
export type MyEmailPreferencesUpdate = Schemas['MyEmailPreferencesUpdate'];
export type EmailLogEntry = Schemas['EmailLogEntry'];
export type EmailLogPage = Schemas['EmailLogPage'];
export type EmailStatus = Schemas['EmailStatus'];
export type EmailPurpose = Schemas['EmailPurpose'];
export type EmailSummary = Schemas['EmailSummary'];
export type EmailSuppression = Schemas['EmailSuppression'];
export type EmailSuppressionList = Schemas['EmailSuppressionList'];
export type SuppressionReason = Schemas['SuppressionReason'];
export type EmailRecipientEmployee = Schemas['NotificationEmployee'];

/** The log's query (T-0173 S2): Saudi days `YYYY-MM-DD`, both included. */
export interface EmailLogQuery {
  status?: EmailStatus;
  purpose?: EmailPurpose;
  from?: string;
  to?: string;
  cursor?: string;
  limit?: number;
}

type Result<T> = { data?: T; error?: unknown; response: Response };

/** A 204 has no body: success is the status alone (reported as `data: true` for `callApi`). */
async function noContent(call: Promise<{ error?: unknown; response: Response }>): Promise<Result<true>> {
  const result = await call;
  return result.response.ok ? { data: true, response: result.response } : { error: result.error, response: result.response };
}

/** The permission that reads and changes the company's e-mail settings (T-0173 S1, HR_ADMIN). */
export const EMAIL_MANAGE = 'alerts.email.manage';

/**
 * Notice e-mail calls: the company's settings and test mail, the caller's own choices (T-0173 S1); the mail log,
 * "send again", the summary and the members not mailed (S2). Every company call needs `alerts.email.manage`.
 */
export const emailApi = {
  getSettings: (client: ApiClient) => client.GET('/v1/alerts/email/settings'),
  updateSettings: (client: ApiClient, body: EmailSettingsUpdate) => client.PUT('/v1/alerts/email/settings', { body }),
  sendTest: (client: ApiClient) => client.POST('/v1/alerts/email/test'),
  getMine: (client: ApiClient) => client.GET('/v1/me/email-preferences'),
  updateMine: (client: ApiClient, body: MyEmailPreferencesUpdate) => client.PUT('/v1/me/email-preferences', { body }),
  log: (client: ApiClient, query: EmailLogQuery) => client.GET('/v1/alerts/email/log', { params: { query } }),
  resend: (client: ApiClient, outboxId: string) =>
    client.POST('/v1/alerts/email/log/{outbox_id}/resend', { params: { path: { outbox_id: outboxId } } }),
  summary: (client: ApiClient) => client.GET('/v1/alerts/email/summary'),
  suppressions: (client: ApiClient) => client.GET('/v1/alerts/email/suppressions'),
  suppress: (client: ApiClient, membershipId: string) =>
    client.POST('/v1/alerts/email/suppressions', { body: { membership_id: membershipId } }),
  clearSuppression: (client: ApiClient, membershipId: string) =>
    noContent(client.DELETE('/v1/alerts/email/suppressions/{membership_id}', { params: { path: { membership_id: membershipId } } })),
};
