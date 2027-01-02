import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { type CalculationSettings, type CalculationSettingsInput, type Stated, inputOf } from './calcSettingsModel';

const ofGroup = (payGroupId: string) => ({ path: { pay_group_id: payGroupId } });

/**
 * The calculation-settings calls (T-0251 S1; PROTOCOL §4: the generated client only). Reading needs
 * `payroll.run.read`, a change `payroll.component.manage`. `payGroupId` null = the company default.
 */
export const calcSettingsApi = {
  read: (client: ApiClient, payGroupId: string | null) =>
    payGroupId
      ? client.GET('/v1/payroll/pay-groups/{pay_group_id}/calculation-settings', { params: ofGroup(payGroupId) })
      : client.GET('/v1/payroll/calculation-settings'),
  /** Replaces what the scope stated: a setting sent as null is not stated any more. */
  save: (client: ApiClient, payGroupId: string | null, body: CalculationSettingsInput) =>
    payGroupId
      ? client.PUT('/v1/payroll/pay-groups/{pay_group_id}/calculation-settings', { params: ofGroup(payGroupId), body })
      : client.PUT('/v1/payroll/calculation-settings', { body }),
};

/** `unread` = the read before the save failed, so nothing was sent and nothing is saved. */
export type ChangeOutcome = { ok: true; data: CalculationSettings } | { ok: false; failure: ApiFailure; unread: boolean };

/** Saves only what was touched: what is in force now is read first, so what somebody else changed meanwhile stays. */
export async function changeSettings(client: ApiClient, payGroupId: string | null, change: Partial<Stated>): Promise<ChangeOutcome> {
  const now = await callApi(() => calcSettingsApi.read(client, payGroupId));
  if (!now.ok) return { ok: false, failure: now.failure, unread: true };
  const saved = await callApi(() => calcSettingsApi.save(client, payGroupId, inputOf(now.data, change)));
  return saved.ok ? { ok: true, data: saved.data } : { ok: false, failure: saved.failure, unread: false };
}
