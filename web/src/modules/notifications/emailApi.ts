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

/** The permission that reads and changes the company's e-mail settings (T-0173 S1, HR_ADMIN). */
export const EMAIL_MANAGE = 'alerts.email.manage';

/** Notice e-mail calls (T-0173 S1): the company's settings and test mail, the caller's own choices. */
export const emailApi = {
  getSettings: (client: ApiClient) => client.GET('/v1/alerts/email/settings'),
  updateSettings: (client: ApiClient, body: EmailSettingsUpdate) => client.PUT('/v1/alerts/email/settings', { body }),
  sendTest: (client: ApiClient) => client.POST('/v1/alerts/email/test'),
  getMine: (client: ApiClient) => client.GET('/v1/me/email-preferences'),
  updateMine: (client: ApiClient, body: MyEmailPreferencesUpdate) => client.PUT('/v1/me/email-preferences', { body }),
};
