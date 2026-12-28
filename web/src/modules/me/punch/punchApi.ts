import type { ApiClient } from '@datropix/api-client';
import type { PunchNoticeAckInput, PunchReminderMutes, SelfPunchInput } from './punchModel';

/** The notice key of the self-punch privacy notice (T-0242 S4); the server knows no other key here. */
export const SELF_PUNCH_NOTICE = 'time.self_punch';

/**
 * The employee's own check-in / check-out (T-0242 S2), through the generated client only.
 * The position travels in the POST body only — never in a URL, a header or storage (security W2-1).
 */
export const punchApi = {
  status: (client: ApiClient) => client.GET('/v1/me/punch-status'),
  /** "I have read this" for the shown version. Not consent: there is no withdraw call anywhere. */
  acknowledge: (client: ApiClient, body: PunchNoticeAckInput) =>
    client.POST('/v1/me/privacy-notices/{notice_key}/acknowledgements', {
      params: { path: { notice_key: SELF_PUNCH_NOTICE } },
      body,
    }),
  /** The company's punch reminders and which of the two optional ones he muted for himself (T-0265). */
  reminders: (client: ApiClient) => client.GET('/v1/me/punch-reminders'),
  setMutes: (client: ApiClient, body: PunchReminderMutes) => client.PUT('/v1/me/punch-reminders', { body }),
  /** `key`: a fresh uuid per tap, reused only to resend the same tap after a lost answer. */
  punch: (client: ApiClient, key: string, body: SelfPunchInput) =>
    client.POST('/v1/me/punches', { params: { header: { 'Idempotency-Key': key } }, body }),
};
